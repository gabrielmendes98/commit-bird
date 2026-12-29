use super::*;
use base64::engine::general_purpose::STANDARD;

// The model and every size are fixed here, so a request cannot choose them.
const MODEL: &str = "gpt-6-luna";
// Bytes, not tokens: about 60,000 tokens of ordinary text, but more for dense
// text such as digits, code or Chinese. The records have the real counts.
const TEXT: usize = 240_000;
// Three megabytes, encoded.
const PICTURE: usize = 4_000_000;
pub const BODY: usize = 5_000_000;
// A question, notes and ticket drafts can run at the same time.
const AT_ONCE: i64 = 3;

#[derive(serde::Deserialize)]
pub struct Ask {
    instructions: String,
    #[serde(default)]
    text: String,
    image: Option<Picture>,
}
#[derive(serde::Deserialize)]
struct Picture {
    mime: String,
    data: String,
}
struct Answer {
    text: String,
    cut_off: bool,
    tokens_in: Option<i32>,
    tokens_out: Option<i32>,
}

impl Ask {
    fn check(&self) -> Result<()> {
        if self.instructions.trim().is_empty()
            || (self.text.trim().is_empty() && self.image.is_none())
        {
            return Err(BAD);
        }
        let picture = self.image.as_ref().map_or(0, |p| p.data.len());
        if self.instructions.len() + self.text.len() > TEXT || picture > PICTURE {
            return Err(Failure(StatusCode::PAYLOAD_TOO_LARGE, "request_too_large"));
        }
        let Some(picture) = &self.image else {
            return Ok(());
        };
        let starts: &[u8] = match picture.mime.as_str() {
            "image/png" => b"\x89PNG\r\n\x1a\n",
            "image/jpeg" => b"\xff\xd8\xff",
            _ => return Err(BAD),
        };
        STANDARD
            .decode(&picture.data)
            .ok()
            .filter(|bytes| bytes.starts_with(starts))
            .map(|_| ())
            .ok_or(BAD)
    }

    // The provider gets no account, email or file name.
    fn body(&self, tokens: u32) -> Value {
        let mut content = Vec::new();
        if !self.text.is_empty() {
            content.push(json!({"type":"text","text":self.text}));
        }
        if let Some(Picture { mime, data }) = &self.image {
            // "high" caps what a large picture costs. The default does not.
            content.push(json!({"type":"image_url",
                "image_url":{"url":format!("data:{mime};base64,{data}"),"detail":"high"}}));
        }
        // Hidden reasoning is billed as output and would use up the same limit.
        json!({
            "model": MODEL,
            "messages": [
                {"role":"system","content":format!(
                    "{}\n\nKeep the whole answer under {} words. If there is more to say, keep what matters most and still finish the answer.",
                    self.instructions, tokens / 2)},
                {"role":"user","content":content}
            ],
            "max_completion_tokens": tokens,
            "reasoning_effort": "none",
            "store": false
        })
    }
}

fn read(reply: &Value) -> Option<Answer> {
    let choice = &reply["choices"][0];
    let said = |field: &str| {
        choice["message"][field]
            .as_str()
            .filter(|text| !text.trim().is_empty())
    };
    let count = |field: &str| {
        reply["usage"][field]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .filter(|n| *n >= 0)
    };
    Some(Answer {
        text: said("content").or_else(|| said("refusal"))?.to_owned(),
        cut_off: choice["finish_reason"] == "length",
        tokens_in: count("prompt_tokens"),
        tokens_out: count("completion_tokens"),
    })
}

impl Service {
    async fn ask(&self, ask: Ask) -> Result<Answer> {
        let cfg = self.cfg.answers.as_ref().ok_or(DOWN)?;
        let res = self
            .http
            .post(&cfg.endpoint)
            .timeout(Duration::from_secs(45))
            .bearer_auth(&cfg.key)
            .json(&ask.body(cfg.tokens))
            .send()
            .await
            .map_err(|_| DOWN)?;
        if !res.status().is_success() {
            return Err(DOWN);
        }
        read(&provider_json(res).await?).ok_or(DOWN)
    }
}

pub async fn answer(
    State(s): State<App>,
    axum::Extension(session): axum::Extension<VerifiedSession>,
    h: HeaderMap,
    Json(ask): Json<Ask>,
) -> Result<Json<Value>> {
    let id = session.account_id;
    let rid = request_id(&h)?;
    let cfg = s
        .cfg
        .answers
        .as_ref()
        .ok_or(Failure(StatusCode::CONFLICT, "answers_not_enabled"))?;
    ask.check()?;
    // The same steps as for speech: reserve under the account lock, then
    // release it before asking the provider.
    let mut tx = s.db.begin().await?;
    let plan = lock_plan(&mut tx, session).await?;
    let included = cfg.included(&plan);
    if included == 0 {
        return Err(Failure(StatusCode::FORBIDDEN, "answers_not_included"));
    }
    let (used, inflight, duplicate): (i64, i64, bool) = sqlx::query_as(
        "SELECT answers,
         (SELECT count(*) FROM bird.answers WHERE account_id=$1
          AND NOT complete AND created>now()-interval '2 minutes'),
         EXISTS(SELECT 1 FROM bird.answers WHERE account_id=$1 AND request_id=$2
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
    if used >= included {
        return Err(Failure(StatusCode::FORBIDDEN, "allowance_exhausted"));
    }
    if inflight >= AT_ONCE {
        return Err(Failure(StatusCode::TOO_MANY_REQUESTS, "retry_later"));
    }
    let created: DateTime<Utc> = sqlx::query_scalar(
        "INSERT INTO bird.answers AS old(account_id, request_id) VALUES($1,$2)
         ON CONFLICT(account_id, request_id) DO UPDATE SET created=excluded.created
         WHERE NOT old.complete AND old.created<=now()-interval '2 minutes'
         RETURNING created",
    )
    .bind(id)
    .bind(rid)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Failure(StatusCode::CONFLICT, "already_submitted"))?;
    tx.commit().await?;

    // An answer that was paid for counts, even if the desktop is gone by then.
    let worker = s.clone();
    let answer = tokio::spawn(async move {
        tokio::time::timeout(
            Duration::from_secs(50),
            settle(&worker, id, rid, created, ask),
        )
        .await
        .unwrap_or(Err(DOWN))
    })
    .await
    .map_err(|_| DOWN)??;
    // Release the text only to the same, still authorized login.
    let access = s.access(session).await?;
    if access["state"] != "active" {
        return Err(AUTH);
    }
    Ok(Json(
        json!({"text":answer.text,"cutOff":answer.cut_off,"access":access}),
    ))
}

async fn settle(
    s: &Service,
    id: Uuid,
    rid: Uuid,
    created: DateTime<Utc>,
    ask: Ask,
) -> Result<Answer> {
    let result = s.ask(ask).await;
    config::check(&s.db, &s.binding).await?;
    let sql = match result {
        Ok(_) => {
            "UPDATE bird.answers SET complete=true, tokens_in=$4, tokens_out=$5
             WHERE account_id=$1 AND request_id=$2 AND created=$3 AND NOT complete
             AND created>now()-interval '2 minutes'"
        }
        Err(_) => {
            "DELETE FROM bird.answers
             WHERE account_id=$1 AND request_id=$2 AND created=$3 AND NOT complete"
        }
    };
    let mut change = sqlx::query(sql).bind(id).bind(rid).bind(created);
    if let Ok(answer) = &result {
        change = change.bind(answer.tokens_in).bind(answer.tokens_out);
    }
    let affected = change.execute(&s.db).await?.rows_affected();
    let answer = result?;
    if affected != 1 {
        // A deleted account also removes its outstanding usage records.
        return Err(AUTH);
    }
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(text: &str, image: Option<(&str, &[u8])>) -> Ask {
        Ask {
            instructions: "Answer.".into(),
            text: text.into(),
            image: image.map(|(mime, bytes)| Picture {
                mime: mime.into(),
                data: STANDARD.encode(bytes),
            }),
        }
    }

    #[test]
    fn a_request_has_a_question_and_a_bounded_size() {
        let refused = |ask: Ask| ask.check().err().map(|f| f.0.as_u16());
        assert_eq!(refused(ask("question", None)), None);
        assert_eq!(refused(ask(" ", None)), Some(400));
        assert_eq!(refused(ask(&"x".repeat(TEXT - 7), None)), None);
        assert_eq!(refused(ask(&"x".repeat(TEXT - 6), None)), Some(413));
        let png = b"\x89PNG\r\n\x1a\nrest";
        assert_eq!(refused(ask("", Some(("image/png", png)))), None);
        assert_eq!(refused(ask("", Some(("image/jpeg", png)))), Some(400));
        assert_eq!(refused(ask("", Some(("image/gif", b"GIF89a")))), Some(400));
        let large = vec![0; PICTURE];
        assert_eq!(refused(ask("", Some(("image/png", &large)))), Some(413));
        let mut broken = ask("", Some(("image/png", png)));
        broken.image.as_mut().unwrap().data = "%".into();
        assert_eq!(refused(broken), Some(400));
    }

    #[test]
    fn the_provider_request_has_fixed_costs() {
        let body = ask("question", Some(("image/jpeg", b"\xff\xd8\xff"))).body(4000);
        assert_eq!(body["max_completion_tokens"], 4000);
        assert_eq!(body["reasoning_effort"], "none");
        assert_eq!(body["store"], false);
        let content = &body["messages"][1]["content"];
        assert_eq!(content[1]["image_url"]["detail"], "high");
        assert!(
            body["messages"][0]["content"]
                .as_str()
                .unwrap()
                .contains("under 2000 words")
        );
    }

    #[test]
    fn odd_replies_are_failures_and_odd_counts_are_unknown() {
        for reply in [
            json!({}),
            json!({"choices":[]}),
            json!({"choices":[{"message":{"content":" "}}]}),
        ] {
            assert!(read(&reply).is_none(), "{reply}");
        }
        let reply = json!({"choices":[{"message":{"content":null,"refusal":"No."},"finish_reason":"length"}],
            "usage":{"prompt_tokens":-1,"completion_tokens":7}});
        let answer = read(&reply).unwrap();
        assert_eq!((answer.text.as_str(), answer.cut_off), ("No.", true));
        assert_eq!((answer.tokens_in, answer.tokens_out), (None, Some(7)));
    }
}
