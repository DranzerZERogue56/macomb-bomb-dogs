use domain::ids::{DocumentId, ProgramId};
use domain::kinds::DocumentKind;
use sqlx::PgExecutor;

#[derive(Debug, Clone)]
pub struct CurrentDocument {
    pub id: DocumentId,
    pub kind: DocumentKind,
    pub version: i32,
    pub title: String,
    pub body_text: String,
    pub body_sha256: Vec<u8>,
}

/// The latest version of every form a program needs. With `for_guardian`,
/// the guardian consent form is added (design §6b).
pub async fn current_for_program(
    exec: impl PgExecutor<'_>,
    program: ProgramId,
    for_guardian: bool,
) -> Result<Vec<CurrentDocument>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"SELECT DISTINCT ON (d.kind)
                  d.id, d.kind::text AS "kind!", d.version, d.title, d.body_text, d.body_sha256
           FROM documents d
           WHERE d.kind IN (SELECT r.document_kind FROM program_required_documents r WHERE r.program_id = $1)
              OR ($2 AND d.kind = 'guardian_consent')
           ORDER BY d.kind, d.version DESC
           LIMIT 20"#,
        program.uuid(),
        for_guardian,
    )
    .fetch_all(exec)
    .await?;
    rows.into_iter()
        .map(|r| {
            Ok(CurrentDocument {
                id: DocumentId::from_uuid(r.id),
                kind: DocumentKind::from_db(&r.kind).map_err(|e| sqlx::Error::Decode(e.into()))?,
                version: r.version,
                title: r.title,
                body_text: r.body_text,
                body_sha256: r.body_sha256,
            })
        })
        .collect()
}
