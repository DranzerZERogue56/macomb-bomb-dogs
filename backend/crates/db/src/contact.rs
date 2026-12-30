use domain::ids::ContactId;
use sqlx::PgConnection;

pub struct NewContact<'a> {
    pub full_name: &'a str,
    pub email: &'a str,
    pub subject: &'a str,
    pub body: &'a str,
    pub ip: &'a str,
}

pub async fn insert(conn: &mut PgConnection, c: &NewContact<'_>) -> Result<ContactId, sqlx::Error> {
    let id = ContactId::new();
    sqlx::query!(
        "INSERT INTO contact_messages (id, full_name, email, subject, body, ip)
         VALUES ($1, $2, $3, $4, $5, ($6::text)::inet)",
        id.uuid(),
        c.full_name,
        c.email,
        c.subject,
        c.body,
        c.ip,
    )
    .execute(conn)
    .await?;
    Ok(id)
}

#[derive(Debug, Clone)]
pub struct ContactMessage {
    pub full_name: String,
    pub email: String,
    pub subject: String,
    pub body: String,
}

pub async fn get(
    pool: &sqlx::PgPool,
    id: uuid::Uuid,
) -> Result<Option<ContactMessage>, sqlx::Error> {
    sqlx::query_as!(
        ContactMessage,
        "SELECT full_name, email, subject, body FROM contact_messages WHERE id = $1",
        id
    )
    .fetch_optional(pool)
    .await
}
