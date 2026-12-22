use domain::ids::AuditId;
use sqlx::PgConnection;
use uuid::Uuid;

/// Records who did what, in the caller's transaction (design D10).
/// `fields` are field NAMES only, never values.
pub async fn record(
    conn: &mut PgConnection,
    actor: &str,
    action: &str,
    entity: &str,
    entity_id: Uuid,
    fields: &[&str],
    request_id: &str,
) -> Result<(), sqlx::Error> {
    let fields: Vec<String> = fields.iter().map(|f| (*f).to_owned()).collect();
    sqlx::query!(
        "INSERT INTO audit_events (id, actor, action, entity, entity_id, fields, request_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
        AuditId::new().uuid(),
        actor,
        action,
        entity,
        entity_id,
        &fields,
        request_id,
    )
    .execute(conn)
    .await?;
    Ok(())
}
