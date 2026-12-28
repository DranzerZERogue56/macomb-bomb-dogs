//! The upload queue and public documents (design §18).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod common;

use common::*;

const FALCONS: &str = "01940000-0000-7000-8000-000000000002";
const PDF: &[u8] = b"%PDF-1.7\n1 0 obj<<>>endobj\n%%EOF\n";

async fn send(user: &mut User<'_>, path: &str, body: &[u8], kind: &'static str) -> Reply {
    user.send_with(reqwest::Method::POST, path, Some(body.to_vec()), kind, &[])
        .await
}

#[tokio::test]
async fn documents_are_queued_processed_and_downloaded() {
    let db = TestDb::new().await;
    let srv = server(&db, "files").await;
    let mut coach = admin_user(&srv, &db, "coach@lba.test", Some("macomb-bomb-dogs")).await;
    let mine = format!("/api/v1/admin/files?title=Team%20rules&team_id={BOMB_DOGS}");

    // A coach can't post league-wide or for another team.
    let r = send(
        &mut coach,
        "/api/v1/admin/files?title=x",
        PDF,
        "application/pdf",
    )
    .await;
    assert_eq!(r.status, 403, "{}", r.body);
    let other = format!("/api/v1/admin/files?title=x&team_id={FALCONS}");
    let r = send(&mut coach, &other, PDF, "application/pdf").await;
    assert_eq!(r.status, 404, "{}", r.body);
    // Not a PDF, or the wrong type, is refused while they wait.
    let r = send(&mut coach, &mine, b"<html></html>", "application/pdf").await;
    assert_eq!(r.status, 422, "{}", r.body);
    let r = send(&mut coach, &mine, PDF, "text/html").await;
    assert_eq!(r.status, 415, "{}", r.body);
    assert_eq!(db.count("SELECT count(*) FROM uploads").await, 0);

    // Queued: answered at once, nothing public yet.
    let queued = send(&mut coach, &mine, PDF, "application/pdf").await;
    let (before, _) = srv.get("/api/v1/files?team=macomb-bomb-dogs").await;
    assert_eq!(before.body["files"].as_array().unwrap().len(), 0);
    let done = processed(&srv, &mut coach, &queued).await;
    assert_eq!(done["status"], "ready", "{done}");
    assert_eq!(
        db.count("SELECT count(*) FROM uploads WHERE data IS NULL")
            .await,
        1
    );

    // Running the same job again changes nothing.
    sqlx::query("UPDATE jobs SET status = 'queued' WHERE kind = 'process_upload'")
        .execute(&db.owner)
        .await
        .unwrap();
    srv.drain_jobs().await;
    assert_eq!(db.count("SELECT count(*) FROM team_files").await, 1);

    let (list, _) = srv.get("/api/v1/files?team=macomb-bomb-dogs").await;
    assert_eq!(list.body["files"][0]["title"], "Team rules");
    let (home, _) = srv.get("/api/v1/files").await;
    assert_eq!(home.body["files"].as_array().unwrap().len(), 0, "team only");
    let url = list.body["files"][0]["url"].as_str().unwrap().to_owned();
    let file = srv
        .client
        .get(format!("{}{url}", srv.base))
        .send()
        .await
        .unwrap();
    assert_eq!(file.status(), 200);
    assert_eq!(file.headers()["content-type"], "application/pdf");
    assert_eq!(
        file.headers()["content-disposition"],
        "attachment; filename=\"team-rules.pdf\""
    );
    assert_eq!(file.bytes().await.unwrap().as_ref(), PDF);

    // A PDF with a script gets through the quick check and fails in the queue.
    let nasty = b"%PDF-1.7\n<</S/JavaScript/JS(app.alert(1))>>\n%%EOF";
    let queued = send(&mut coach, &mine, nasty, "application/pdf").await;
    let done = processed(&srv, &mut coach, &queued).await;
    assert_eq!(done["status"], "failed", "{done}");
    assert!(
        done["error"].as_str().unwrap().contains("scripts"),
        "{done}"
    );
    assert_eq!(db.count("SELECT count(*) FROM team_files").await, 1);

    // The league's documents show everywhere; a coach can't remove them.
    let mut boss = admin_user(&srv, &db, "boss@lba.test", None).await;
    let queued = send(
        &mut boss,
        "/api/v1/admin/files?title=League%20rules",
        PDF,
        "application/pdf",
    )
    .await;
    assert_eq!(processed(&srv, &mut boss, &queued).await["status"], "ready");
    let (team, _) = srv.get("/api/v1/files?team=macomb-bomb-dogs").await;
    assert_eq!(team.body["files"].as_array().unwrap().len(), 2);
    let league: String =
        sqlx::query_scalar("SELECT id::text FROM team_files WHERE team_id IS NULL")
            .fetch_one(&db.owner)
            .await
            .unwrap();
    let r = coach.delete(&format!("/api/v1/admin/files/{league}")).await;
    assert_eq!(r.status, 404, "{}", r.body);
    // A coach doesn't see the league's uploads.
    let r = coach.get("/api/v1/admin/uploads").await;
    assert_eq!(r.body["uploads"].as_array().unwrap().len(), 2, "{}", r.body);

    // Removing their own takes it off the list and stops the download.
    let team_file = done_id(&db).await;
    let r = coach
        .delete(&format!("/api/v1/admin/files/{team_file}"))
        .await;
    assert_eq!(r.status, 204, "{}", r.body);
    let (gone, _) = srv.get(&url).await;
    assert_eq!(gone.status, 404);
}

async fn done_id(db: &TestDb) -> String {
    sqlx::query_scalar("SELECT id::text FROM team_files WHERE team_id IS NOT NULL")
        .fetch_one(&db.owner)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_broken_photo_fails_in_the_queue_and_the_queue_has_a_limit() {
    let db = TestDb::new().await;
    let srv = server(&db, "queue").await;
    let mut coach = admin_user(&srv, &db, "coach@lba.test", Some("macomb-bomb-dogs")).await;
    let upload = format!("/api/v1/admin/teams/{BOMB_DOGS}/photos?alt_text=Broken");
    // Looks like a PNG at the start, then stops.
    let broken = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0];
    let queued = send(&mut coach, &upload, &broken, "image/png").await;
    let done = processed(&srv, &mut coach, &queued).await;
    assert_eq!(done["status"], "failed", "{done}");
    assert!(done["error"].is_string(), "{done}");
    assert_eq!(db.count("SELECT count(*) FROM photos").await, 0);

    // Twenty waiting is the most.
    for i in 0..20 {
        let mut file = broken.to_vec();
        file.push(i);
        let r = send(&mut coach, &upload, &file, "image/png").await;
        assert_eq!(r.status, 202, "{}", r.body);
    }
    let r = send(&mut coach, &upload, &broken, "image/png").await;
    assert_eq!(r.status, 409, "{}", r.body);

    // Stuck ones are given up on and their bytes dropped.
    sqlx::query(
        "UPDATE uploads SET created_at = now() - interval '2 hours' WHERE status = 'queued'",
    )
    .execute(&db.owner)
    .await
    .unwrap();
    srv.worker.sweep().await.unwrap();
    assert_eq!(
        db.count("SELECT count(*) FROM uploads WHERE data IS NOT NULL")
            .await,
        0
    );
    let r = coach.get("/api/v1/admin/uploads").await;
    assert_eq!(r.body["uploads"][0]["status"], "failed", "{}", r.body);

    // The database keeps coaches to their own team even without the API.
    let pools = db.pools().await;
    let r = sqlx::query(
        "INSERT INTO uploads (id, team_id, kind, data, content_type, label, uploaded_by)
         SELECT gen_random_uuid(), $1::uuid, 'pdf', '\\x25'::bytea, 'application/pdf', 'x', id FROM accounts LIMIT 1",
    )
    .bind(FALCONS)
    .execute(&pools.write)
    .await;
    assert!(r.is_err(), "no admin scope set");
}
