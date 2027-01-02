use super::*;
use axum::body::Bytes;
use reqwest::multipart::{Form, Part};

// The provider bills short pieces as at least ten seconds. Counting at least
// five keeps the real cost at no more than twice the counted time.
pub const SHORTEST: i32 = 5;

fn duration(wav: &[u8]) -> Result<i32> {
    // Only the desktop mixer's canonical mono, 16 kHz 16-bit PCM layout.
    if wav.len() < 46
        || wav.len() > 1_920_044
        || !wav.len().is_multiple_of(2)
        || &wav[..4] != b"RIFF"
        || wav[4..8] != ((wav.len() - 8) as u32).to_le_bytes()
        || &wav[8..36] != b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0"
        || &wav[36..40] != b"data"
        || wav[40..44] != ((wav.len() - 44) as u32).to_le_bytes()
    {
        return Err(BAD);
    }
    Ok(((wav.len() - 44).div_ceil(32_000) as i32).max(SHORTEST))
}
impl Service {
    async fn upload(&self, wav: Bytes, lang: &str) -> Result<String> {
        let form = Form::new()
            .part(
                "file",
                Part::bytes(wav.to_vec())
                    .file_name("segment.wav")
                    .mime_str("audio/wav")
                    .map_err(|_| BAD)?,
            )
            .text("language", lang.to_owned())
            .text(
                "model",
                if self.cfg.provider == "openai" {
                    "gpt-4o-mini-transcribe"
                } else {
                    "whisper-large-v3-turbo"
                },
            );
        let res = self
            .http
            .post(&self.cfg.endpoint)
            .bearer_auth(&self.cfg.key)
            .multipart(form)
            .send()
            .await
            .map_err(|_| DOWN)?;
        if !res.status().is_success() {
            return Err(DOWN);
        }
        let value = provider_json(res).await?;
        value["text"].as_str().map(str::to_string).ok_or(DOWN)
    }
}
pub async fn transcribe(
    State(s): State<App>,
    axum::Extension(session): axum::Extension<VerifiedSession>,
    h: HeaderMap,
    wav: Bytes,
) -> Result<Json<Value>> {
    let id = session.account_id;
    let rid = request_id(&h)?;
    let lang = h
        .get("x-audio-language")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("en");
    if !matches!(
        lang,
        "en" | "pt" | "es" | "fr" | "de" | "it" | "ja" | "ko" | "zh"
    ) || h.get("content-type").is_none_or(|v| v != "audio/wav")
    {
        return Err(BAD);
    }
    let seconds = duration(&wav)?;
    // Serialize reservations per account, then release all locks before upstream I/O.
    let mut tx = s.db.begin().await?;
    let plan = lock_plan(&mut tx, session).await?;
    // Work already in progress keeps its slot and request ID when the
    // allowance resets, while its seconds count toward the earlier period.
    let (used, inflight, duplicate): (i64, i64, bool) = sqlx::query_as(
        "SELECT used,
         (SELECT count(*) FROM bird.chunks WHERE account_id=$1
          AND NOT complete AND created>now()-interval '2 minutes'),
         EXISTS(SELECT 1 FROM bird.chunks WHERE account_id=$1 AND request_id=$2
          AND (complete OR created>now()-interval '2 minutes'))
         FROM bird.allowance WHERE account_id=$1",
    )
    .bind(id)
    .bind(rid)
    .fetch_one(&mut *tx)
    .await?;
    if duplicate {
        return Err(Failure(StatusCode::CONFLICT, "already_submitted"));
    }
    if used + i64::from(seconds) > s.cfg.included(&plan) {
        return Err(Failure(StatusCode::FORBIDDEN, "allowance_exhausted"));
    }
    if inflight >= 2 {
        return Err(Failure(StatusCode::TOO_MANY_REQUESTS, "retry_later"));
    }
    // Reclaim an expired reservation immediately, even between cleanup runs.
    // Its database timestamp identifies this particular attempt at settlement.
    let created: DateTime<Utc> = sqlx::query_scalar(
        "INSERT INTO bird.chunks AS old(account_id, request_id, seconds)
         VALUES($1,$2,$3)
         ON CONFLICT(account_id, request_id) DO UPDATE
         SET seconds=excluded.seconds, created=excluded.created
         WHERE NOT old.complete AND old.created<=now()-interval '2 minutes'
         RETURNING created",
    )
    .bind(id)
    .bind(rid)
    .bind(seconds)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Failure(StatusCode::CONFLICT, "already_submitted"))?;
    // Commit both reservations together. A late failure may still cost the
    // operator money, so only the personal allowance is refunded on error.
    // The row lock ends before upload and covers all accounts and replicas.
    let dispatched = i64::from(seconds.max(10));
    let funded = sqlx::query(
        "INSERT INTO bird.speech_dispatch AS budget(month_utc,seconds)
         SELECT date_trunc('month',statement_timestamp() AT TIME ZONE 'UTC')::date,$1::bigint
         WHERE $1::bigint <= $2
         ON CONFLICT(month_utc) DO UPDATE SET seconds=budget.seconds+excluded.seconds
         WHERE budget.seconds <= $2-excluded.seconds",
    )
    .bind(dispatched)
    .bind(s.cfg.speech_budget)
    .execute(&mut *tx)
    .await?;
    if funded.rows_affected() == 0 {
        return Err(Failure(
            StatusCode::SERVICE_UNAVAILABLE,
            "included_speech_paused",
        ));
    }
    tx.commit().await?;

    // Once accepted, a client disconnect must not abandon the provider result
    // and turn a completed upload into a refundable reservation.
    let worker = s.clone();
    let lang = lang.to_owned();
    let text = tokio::spawn(async move {
        tokio::time::timeout(
            Duration::from_secs(45),
            settle(&worker, id, rid, created, wav, &lang),
        )
        .await
        .unwrap_or(Err(DOWN))
    })
    .await
    .map_err(|_| DOWN)??;
    // The provider already completed the work. Keep its usage charge, but
    // release the transcript only to the same, still-authorized login.
    let access = s.access(session).await?;
    if access["state"] != "active" {
        return Err(AUTH);
    }
    Ok(Json(json!({"text":text,"access":access})))
}

async fn settle(
    s: &Service,
    id: Uuid,
    rid: Uuid,
    created: DateTime<Utc>,
    wav: Bytes,
    lang: &str,
) -> Result<String> {
    let result = s.upload(wav, lang).await;
    config::check(&s.db, &s.binding).await?;
    let sql = if result.is_ok() {
        "UPDATE bird.chunks SET complete=true
         WHERE account_id=$1 AND request_id=$2 AND created=$3 AND NOT complete
         AND created>now()-interval '2 minutes'"
    } else {
        "DELETE FROM bird.chunks
         WHERE account_id=$1 AND request_id=$2 AND created=$3 AND NOT complete"
    };
    let affected = sqlx::query(sql)
        .bind(id)
        .bind(rid)
        .bind(created)
        .execute(&s.db)
        .await?
        .rows_affected();
    let text = result?;
    if affected != 1 {
        // A deleted account also removes its outstanding usage records.
        return Err(AUTH);
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duration_rejects_fake_sizes() {
        assert!(duration(&[]).is_err());
        assert!(duration(&[0; 65536]).is_err());
    }
    #[test]
    fn a_short_piece_counts_as_five_seconds() {
        let counted = |samples: u32| {
            let bytes = samples * 2;
            let mut wav = b"RIFF".to_vec();
            wav.extend((bytes + 36).to_le_bytes());
            wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0data");
            wav.extend(bytes.to_le_bytes());
            wav.resize(44 + bytes as usize, 0);
            duration(&wav).ok()
        };
        for (samples, seconds) in [(1, 5), (16_000, 5), (80_000, 5), (80_001, 6), (960_000, 60)] {
            assert_eq!(counted(samples), Some(seconds), "{samples}");
        }
        assert_eq!(counted(960_001), None);
    }
}
