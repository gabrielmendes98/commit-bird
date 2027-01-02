use super::*;
use serde::Deserialize;

#[derive(Deserialize)]
pub struct Identity {
    action: String,
    email: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    otp: String,
    challenge: String,
}
impl Service {
    async fn identity_call(&self, path: &str, data: Value, auth: Option<&str>) -> Result<Value> {
        let url = format!("{}/auth/v1/{path}", self.binding.issuer);
        let mut req = self
            .http
            .request(
                if auth.is_some() {
                    reqwest::Method::PUT
                } else {
                    reqwest::Method::POST
                },
                url,
            )
            .header("apikey", &self.cfg.public)
            .json(&data);
        if let Some(access) = auth {
            req = req.bearer_auth(access);
        }
        let res = req.send().await.map_err(|_| DOWN)?;
        if res.status().is_server_error() {
            return Err(DOWN);
        }
        if res.status() == 429 {
            return Err(Failure(StatusCode::TOO_MANY_REQUESTS, "retry_later"));
        }
        if !res.status().is_success() {
            return Err(Failure(
                StatusCode::UNAUTHORIZED,
                "check_details_or_request_new_code",
            ));
        }
        provider_json(res).await
    }
}

fn confirmed_id(user: &Value, email: &str) -> Result<Uuid> {
    if !user["email_confirmed_at"].is_string()
        || user["email"]
            .as_str()
            .is_none_or(|v| !v.eq_ignore_ascii_case(email))
    {
        return Err(AUTH);
    }
    Uuid::parse_str(user["id"].as_str().ok_or(AUTH)?).map_err(|_| AUTH)
}

// Only a verified recovery code can revoke existing logins. Commit that
// revocation before changing the password, even if the provider reply is lost.
// The one-minute window outlasts the bounded provider call and expires on its
// own after a crash. No database lock spans an external request.
async fn begin_reset(
    s: &Service,
    id: Uuid,
    email: &str,
    started: DateTime<Utc>,
) -> Result<DateTime<Utc>> {
    let mut tx = s.db.begin().await?;
    let until: DateTime<Utc> = sqlx::query_scalar(
        "INSERT INTO bird.accounts AS a(id,email,sign_in_after)
         VALUES ($1,$2,clock_timestamp()+interval '1 minute')
         ON CONFLICT(id) DO UPDATE SET sign_in_after=clock_timestamp()+interval '1 minute'
         WHERE NOT a.deleting AND (a.sign_in_after IS NULL OR a.sign_in_after<$3)
         RETURNING sign_in_after",
    )
    .bind(id)
    .bind(email)
    .bind(started)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AUTH)?;
    revoke_sessions(&mut tx, id).await?;
    tx.commit().await?;
    Ok(until)
}

pub async fn identity(
    State(s): State<App>,
    h: HeaderMap,
    Json(i): Json<Identity>,
) -> Result<Json<Value>> {
    if h.get("origin").and_then(|v| v.to_str().ok()) != Some(&s.binding.origin) {
        return Err(BAD);
    }
    let email = i.email.trim().to_lowercase();
    if !email.contains('@')
        || email.len() > 254
        || i.password.len() > 512
        || i.otp.len() > 12
        || B64.decode(&i.challenge).ok().is_none_or(|v| v.len() != 32)
    {
        return Err(BAD);
    }
    let started = s.limit(&format!("email:{email}"), 10).await?;
    let mut reset = None;
    let credentials = json!({"email":email,"password":i.password});
    let user = match i.action.as_str() {
        "signup" | "recover" | "resend" => {
            let (path, params) = match i.action.as_str() {
                "signup" if i.password.len() >= 8 => ("signup", credentials),
                "recover" => ("recover", json!({"email":email})),
                "resend" => ("resend", json!({"type":"signup","email":email})),
                _ => return Err(BAD),
            };
            match s.identity_call(path, params, None).await {
                Ok(_) | Err(Failure(StatusCode::UNAUTHORIZED, _)) => {
                    return Ok(Json(json!({"sent":true})));
                }
                Err(e) => return Err(e),
            }
        }
        "reset" if i.password.len() >= 8 => {
            let verified = s
                .identity_call(
                    "verify",
                    json!({"type":"recovery","email":email,"token":i.otp}),
                    None,
                )
                .await?;
            let token = verified["access_token"].as_str().ok_or(AUTH)?;
            let id = confirmed_id(&verified["user"], &email)?;
            reset = Some((id, begin_reset(&s, id, &email, started).await?));
            s.identity_call("user", json!({"password":i.password}), Some(token))
                .await?
        }
        "confirm" => s
            .identity_call(
                "verify",
                json!({"email":email,"token":i.otp,"type":"signup"}),
                None,
            )
            .await?["user"]
            .take(),
        "login" => s
            .identity_call("token?grant_type=password", credentials, None)
            .await?["user"]
            .take(),
        _ => return Err(BAD),
    };
    let id = confirmed_id(&user, &email)?;
    let code = random()?;
    let mut tx = s.db.begin().await?;
    let account = if let Some((verified, until)) = reset {
        if id != verified {
            return Err(AUTH);
        }
        sqlx::query(
            "UPDATE bird.accounts SET email=$2, sign_in_after=clock_timestamp()
             WHERE id=$1 AND sign_in_after=$3 AND sign_in_after>clock_timestamp() AND NOT deleting",
        )
        .bind(id)
        .bind(email)
        .bind(until)
        .execute(&mut *tx)
        .await?
    } else {
        sqlx::query(
            "INSERT INTO bird.accounts AS a(id,email) VALUES ($1,$2)
             ON CONFLICT(id) DO UPDATE SET email=excluded.email
             WHERE NOT a.deleting AND (a.sign_in_after IS NULL OR a.sign_in_after<$3)",
        )
        .bind(id)
        .bind(email)
        .bind(started)
        .execute(&mut *tx)
        .await?
    };
    if account.rows_affected() == 0 {
        return Err(AUTH);
    }
    sqlx::query(
        "INSERT INTO bird.access(account_id,billing_owner) VALUES($1,$1) ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("INSERT INTO bird.grants(digest,challenge,account_id) VALUES ($1,$2,$3)")
        .bind(hash(&code))
        .bind(i.challenge)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(json!({"code":code})))
}

#[derive(Deserialize)]
pub struct Exchange {
    code: String,
    verifier: String,
}
pub async fn exchange(State(s): State<App>, Json(body): Json<Exchange>) -> Result<Json<Value>> {
    if body.code.len() != 43 || body.verifier.len() != 43 {
        return Err(AUTH);
    }
    let mut tx = s.db.begin().await?;
    // Serialize exchange, password changes and deletion in account-first order.
    let digest = hash(&body.code);
    let id: Uuid = sqlx::query_scalar(
        "SELECT a.id FROM bird.accounts a JOIN bird.grants g ON g.account_id=a.id
         WHERE g.digest=$1 AND g.challenge=$2 AND g.expires>now() AND NOT a.deleting
         AND (a.sign_in_after IS NULL OR a.sign_in_after<=now()) FOR UPDATE OF a",
    )
    .bind(&digest)
    .bind(B64.encode(hash(&body.verifier)))
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AUTH)?;
    let consumed = sqlx::query(
        "DELETE FROM bird.grants WHERE digest=$1 AND account_id=$2 AND expires>clock_timestamp()",
    )
    .bind(digest)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if consumed.rows_affected() != 1 {
        return Err(AUTH);
    }
    let access = random()?;
    let refresh = random()?;
    let exp: DateTime<Utc> = sqlx::query_scalar(
        "INSERT INTO bird.sessions(token,refresh,account_id) VALUES($1,$2,$3) RETURNING expires",
    )
    .bind(hash(&access))
    .bind(hash(&refresh))
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(
        json!({"id":id,"token":access,"refresh":refresh,"expiresAt":exp}),
    ))
}
#[derive(Deserialize)]
pub struct Refresh {
    refresh: String,
}
pub async fn refresh(State(s): State<App>, Json(body): Json<Refresh>) -> Result<Json<Value>> {
    let token = random()?;
    let refresh = random()?;
    let (id, expires): (Uuid, DateTime<Utc>) = sqlx::query_as(
        "UPDATE bird.sessions AS s SET token=$1, refresh=$2,
         expires=least(valid_until,now()+interval '15 minutes')
         WHERE refresh=$3 AND valid_until>now() AND EXISTS (
             SELECT 1 FROM bird.accounts WHERE id=s.account_id AND NOT deleting
         ) RETURNING account_id, expires",
    )
    .bind(hash(&token))
    .bind(hash(&refresh))
    .bind(hash(&body.refresh))
    .fetch_optional(&s.db)
    .await?
    .ok_or(AUTH)?;
    Ok(Json(
        json!({"id":id,"token":token,"refresh":refresh,"expiresAt":expires}),
    ))
}
async fn revoke_sessions(db: &mut sqlx::PgConnection, id: Uuid) -> Result<()> {
    sqlx::query("DELETE FROM bird.sessions WHERE account_id=$1")
        .bind(id)
        .execute(&mut *db)
        .await?;
    sqlx::query("DELETE FROM bird.grants WHERE account_id=$1")
        .bind(id)
        .execute(&mut *db)
        .await?;
    Ok(())
}

pub async fn logout_all(State(s): State<App>, h: HeaderMap) -> Result<StatusCode> {
    if h.get("x-confirm-sign-out")
        .is_none_or(|v| v != "all-devices")
    {
        return Err(BAD);
    }
    let session = s.identify(&h).await?;
    let mut tx = s.db.begin().await?;
    // Order operations like exchange and password recovery. The cutoff also
    // invalidates login attempts that are still waiting for the issuer.
    sqlx::query(
        "UPDATE bird.accounts SET sign_in_after=clock_timestamp()
         WHERE id=$1 AND NOT deleting
         AND (sign_in_after IS NULL OR sign_in_after<=clock_timestamp()) RETURNING id",
    )
    .bind(session.account_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AUTH)?;
    sqlx::query(
        "SELECT 1 FROM bird.sessions WHERE account_id=$1 AND token=$2
         AND expires>clock_timestamp() AND valid_until>clock_timestamp() FOR UPDATE",
    )
    .bind(session.account_id)
    .bind(bearer(&h)?)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AUTH)?;
    revoke_sessions(&mut tx, session.account_id).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn logout(State(s): State<App>, h: HeaderMap) -> Result<StatusCode> {
    sqlx::query("DELETE FROM bird.sessions WHERE token=$1")
        .bind(bearer(&h)?)
        .execute(&s.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
pub async fn delete(State(s): State<App>, h: HeaderMap) -> Result<StatusCode> {
    if h.get("x-confirm-delete")
        .is_none_or(|v| v != "delete-my-account")
    {
        return Err(BAD);
    }
    let credential = bearer(&h)?;
    let (account, started): (Uuid, bool) = sqlx::query_as(
        "SELECT a.id, a.deleting FROM bird.sessions s JOIN bird.accounts a ON s.account_id=a.id
         WHERE token=$1 AND expires>now() AND valid_until>now()",
    )
    .bind(&credential)
    .fetch_optional(&s.db)
    .await?
    .ok_or(AUTH)?;
    let lock = if started {
        None
    } else {
        billing::before_deletion(&s, account).await?
    };
    let mut tx = s.db.begin().await?;
    let (id,paid,safe):(Uuid,bool,bool)=sqlx::query_as("SELECT a.id, x.subscription_ref IS NOT NULL, a.deleting OR ($2 IS NULL AND x.customer_ref IS NULL) OR COALESCE(x.billing_lock=$2 AND x.billing_lock>now(),false) FROM bird.sessions s JOIN bird.accounts a ON s.account_id=a.id JOIN bird.access x ON x.account_id=a.id WHERE token=$1 AND expires>now() AND valid_until>now() FOR UPDATE OF a,x")
        .bind(&credential).bind(lock).fetch_optional(&mut *tx).await?.ok_or(AUTH)?;
    let shared: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM bird.access WHERE billing_owner=$1 AND account_id<>$1)",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if paid || shared || !safe {
        drop(tx);
        if let Some(until) = lock {
            billing::unlock(&s, id, until).await;
            billing::recheck(&s, id).await?;
        }
        return Err(if safe { billing::SUBSCRIBED } else { DOWN });
    }
    sqlx::query("UPDATE bird.accounts SET deleting=true, deletion_retry_at=now()+interval '5 minutes' WHERE id=$1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM bird.sessions WHERE account_id=$1 AND token<>$2")
        .bind(id)
        .bind(credential)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM bird.grants WHERE account_id=$1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    finish_deletion(&s, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// A process exit or provider outage must not require a still-valid desktop
// session. Claim a bounded batch with a lease longer than the provider timeout.
// Never hold a database lock while calling the provider.
pub async fn retry_deletions(s: &App) -> Result<()> {
    for _ in 0..8 {
        config::check(&s.db, &s.binding).await?;
        let id: Option<Uuid> = sqlx::query_scalar(
            "UPDATE bird.accounts SET deletion_retry_at=now()+interval '5 minutes'
             WHERE id=(SELECT a.id FROM bird.accounts a JOIN bird.access x ON x.account_id=a.id
               WHERE a.deleting AND a.deletion_retry_at<=now() AND x.subscription_ref IS NULL
               AND NOT EXISTS(SELECT 1 FROM bird.access b WHERE b.billing_owner=a.id AND b.account_id<>a.id)
               ORDER BY a.deletion_retry_at LIMIT 1 FOR UPDATE OF a,x SKIP LOCKED)
             RETURNING id"
        ).fetch_optional(&s.db).await?;
        let Some(id) = id else { break };
        if finish_deletion(s, id).await.is_err() {
            eprintln!("Account deletion still pending.");
        }
    }
    Ok(())
}

async fn finish_deletion(s: &App, id: Uuid) -> Result<()> {
    let res = s
        .http
        .delete(format!("{}/auth/v1/admin/users/{id}", s.binding.issuer))
        .header("apikey", &s.cfg.admin)
        .send()
        .await
        .map_err(|_| DOWN)?;
    if !res.status().is_success() && res.status() != 404 {
        return Err(DOWN);
    }
    config::check(&s.db, &s.binding).await?;
    sqlx::query("DELETE FROM bird.accounts WHERE id=$1 AND deleting")
        .bind(id)
        .execute(&s.db)
        .await?;
    Ok(())
}
