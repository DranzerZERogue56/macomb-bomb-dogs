# Shared storage for uploaded files: plan

Status: Ben gave the go-ahead (2026-12-29), with the suggestions in "Decisions" below. Steps 1-4 are built (design §23). Steps 5 and 6 happen at going live.

## The problem
Photos and documents are saved in a folder on the server. Copies of the server on **one** machine can share that folder. Copies on **separate** machines can't: a photo saved by one would be missing on the others, and replacing a machine would lose its files.

## Recommendation: Cloudflare R2
R2 is a paid-by-use file store that speaks the same language as Amazon S3, so we aren't locked in.

Price ([Cloudflare's page](https://developers.cloudflare.com/r2/pricing/), checked 2026-12-28):

| | Free each month | After that |
|---|---|---|
| Storage | 10 GB | $0.015 per GB |
| Saving a file | 1 million | $4.50 per million |
| Reading a file | 10 million | $0.36 per million |
| Sending files to visitors | free | free |

A photo here is well under 1 MB once shrunk, so 10 GB is more than 10,000 photos. **Expected cost: $0.** Cloudflare may ask for a card to switch R2 on.

## How it would work
- The storage is **private**. Visitors still get files through our server, so a removed photo or document stops being served, as it does today.
- Cloudflare keeps copies of public files close to visitors, so our server rarely has to fetch them again.
- A setting picks **folder** (your PC and tests, as now) or **shared storage** (live).
- The storage key can only read and write that one bucket. It is kept in the host's secret settings, never in the code.

## Build steps (no account or money needed for 1-4)
1. Add the shared-storage choice to the server, using the Rust library [`object_store`](https://docs.rs/object_store/latest).
2. Test it against a free stand-in that runs in Docker. MinIO, the usual one, is no longer maintained, so I'd use SeaweedFS.
3. Add a `move-media` command that copies the existing folder into the store and checks each file. It deletes nothing.
4. Prove it: three server copies with **no shared folder**; a file uploaded through one is served by all, and removing it works.
5. **You:** make the Cloudflare account and bucket. I write the click-by-click steps.
6. Run the same test against the real bucket before going live.

## Decisions for you
| Question | My suggestion |
|---|---|
| Which store? | R2 |
| Visitors fetch through our server, or straight from the store? | Through our server |
| Keep a second copy in case a file is deleted by mistake? | Yes, a weekly copy, set up at going live |
| Make the account now or at going live? | At going live |

## Not included
Video files (videos stay as YouTube links) and virus scanning of PDFs.

## Step 5: making the Cloudflare account and bucket (yours, at going live)
From Cloudflare's [get started](https://developers.cloudflare.com/r2/get-started/) and [API tokens](https://developers.cloudflare.com/r2/api/tokens/) pages, read 2026-12-29. Screen names may change.

1. Make a Cloudflare account and turn on two-step login.
2. Go to **Storage & databases > R2 > Overview** and finish the checkout to switch R2 on. Expect to be asked for billing details.
3. Create a bucket named `lba-media`. Leave **public access off**.
4. On the R2 overview, under **Account Details**, choose **Manage** next to **API Tokens**, then **Create Account API token**.
5. Permission: **Object Read & Write**. Limit it to the `lba-media` bucket only.
6. Copy the **Access Key ID** and **Secret Access Key** straight into the host's secret settings. The secret is shown once. Never put it in a chat, an email or the code.
7. Note your account ID; the server's address for the bucket is `https://<account ID>.r2.cloudflarestorage.com`.

## Settings for the live server
| Setting | Value |
|---|---|
| `MEDIA_STORE` | `shared` |
| `MEDIA_S3_ENDPOINT` | the address from step 7 |
| `MEDIA_S3_BUCKET` | `lba-media` |
| `MEDIA_S3_REGION` | leave unset (`auto`) |
| `MEDIA_S3_ACCESS_KEY_ID`, `MEDIA_S3_SECRET_ACCESS_KEY` | from step 6 |

Then run `lba-server move-media` once, with `MEDIA_DIR` pointing at the old folder, to copy existing files. It can be run again safely and deletes nothing.
