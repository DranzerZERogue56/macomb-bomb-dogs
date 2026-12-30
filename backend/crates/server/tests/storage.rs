//! Shared storage for uploads (design §23), against a free S3 stand-in.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use api::media::{MediaStore, SharedStore, new_key};
use api::turnstile::Turnstile;
use common::{BOMB_DOGS, TestDb, TestServer, admin_user, loose_limits, processed, server_storing};
use server::media_move::move_media;

fn settings(endpoint: &str) -> SharedStore {
    SharedStore {
        endpoint: endpoint.into(),
        bucket: "lba-media".into(),
        region: "auto".into(),
        access_key_id: "dev_only_key".into(),
        secret_access_key: "dev_only_secret".into(),
    }
}

/// `None` when no stand-in is running (CI and compose.yml always run one).
fn stand_in() -> Option<MediaStore> {
    let url = std::env::var("TEST_S3_ENDPOINT").ok()?;
    Some(MediaStore::shared(&settings(&url), true).unwrap())
}

fn png() -> Vec<u8> {
    let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        40,
        20,
        image::Rgb([200, 150, 20]),
    ));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

async fn fetch(srv: &TestServer, url: &str) -> (u16, Vec<u8>) {
    let r = srv
        .client
        .get(format!("{}{url}", srv.base))
        .send()
        .await
        .unwrap();
    (r.status().as_u16(), r.bytes().await.unwrap().to_vec())
}

#[tokio::test]
async fn saved_files_can_be_read_and_removed() {
    let Some(store) = stand_in() else { return };
    let key = new_key();
    assert_eq!(store.read(&key).await, Ok(None));
    assert!(store.open(&key).await.unwrap().is_none());
    store.save(&key, b"hello").await.unwrap();
    assert_eq!(store.read(&key).await, Ok(Some(b"hello".to_vec())));
    assert_eq!(store.open(&key).await.unwrap().unwrap().1, 5);
    store.delete(&key).await.unwrap();
    store.delete(&key).await.unwrap();
    assert_eq!(store.read(&key).await, Ok(None));
    assert!(store.save("../../escape.jpg", b"x").await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_photo_saved_by_one_server_is_served_by_another() {
    let Some(store) = stand_in() else { return };
    let db = TestDb::new().await;
    // Two servers with separate folders: only the store is shared.
    let server = |name: &'static str| {
        server_storing(
            &db,
            name,
            Turnstile::AlwaysPass,
            loose_limits(),
            Some(store.clone()),
        )
    };
    let a = server("a").await;
    let b = server("b").await;
    let mut coach = admin_user(&a, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;
    let upload = format!("/api/v1/admin/teams/{BOMB_DOGS}/photos?alt_text=Practice");
    let queued = coach
        .send_with(
            reqwest::Method::POST,
            &upload,
            Some(png()),
            "image/png",
            &[],
        )
        .await;
    let done = processed(&a, &mut coach, &queued).await;
    assert_eq!(done["status"], "ready", "{done}");
    let (r, _) = b.get("/api/v1/teams/macomb-bomb-dogs/photos").await;
    let photo = &r.body["photos"][0];
    let url = photo["url"].as_str().unwrap();
    let (status, bytes) = fetch(&b, url).await;
    assert_eq!(status, 200);
    assert_eq!(&bytes[..3], [0xFF, 0xD8, 0xFF]);

    let id = photo["id"].as_str().unwrap();
    let r = coach.delete(&format!("/api/v1/admin/photos/{id}")).await;
    assert_eq!(r.status, 204, "{}", r.body);
    assert_eq!(fetch(&b, url).await.0, 404);
    let key = url.strip_prefix("/media/").unwrap();
    assert_eq!(store.read(key).await, Ok(None), "the file is gone too");
}

/// A store we can't reach is an error, never "no such file".
#[tokio::test(flavor = "multi_thread")]
async fn an_unreachable_store_is_not_a_missing_file() {
    let db = TestDb::new().await;
    let nowhere = MediaStore::shared(&settings("http://127.0.0.1:9"), true).unwrap();
    let srv = server_storing(
        &db,
        "a",
        Turnstile::AlwaysPass,
        loose_limits(),
        Some(nowhere),
    )
    .await;
    srv.verified_account("uploader@example.com").await;
    let key = new_key();
    sqlx::query(
        "INSERT INTO photos (id, team_id, storage_key, width, height, bytes, alt_text, uploaded_by)
         SELECT gen_random_uuid(), $1::uuid, $2, 10, 10, 10, 'x', id FROM accounts",
    )
    .bind(BOMB_DOGS)
    .bind(&key)
    .execute(&db.owner)
    .await
    .unwrap();
    assert_eq!(fetch(&srv, &format!("/media/{key}")).await.0, 500);
}

#[tokio::test]
async fn moving_the_folder_copies_once_and_deletes_nothing() {
    let Some(store) = stand_in() else { return };
    let folder = std::env::temp_dir().join(format!("lba-move-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&folder).unwrap();
    let key = new_key();
    std::fs::write(folder.join(&key), b"photo").unwrap();
    std::fs::write(folder.join("notes.txt"), b"mine").unwrap();

    let first = move_media(&folder, &store).await.unwrap();
    assert_eq!(
        (first.copied, first.already_there, first.not_ours),
        (1, 0, 1)
    );
    assert!(first.failed.is_empty());
    let second = move_media(&folder, &store).await.unwrap();
    assert_eq!((second.copied, second.already_there), (0, 1));
    assert_eq!(store.read(&key).await, Ok(Some(b"photo".to_vec())));
    assert!(folder.join(&key).exists() && folder.join("notes.txt").exists());

    store.delete(&key).await.unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
}
