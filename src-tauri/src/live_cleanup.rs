//! Speculative whole-draft cleanup for a local cleanup provider.
//! Results are reusable only for the exact final transcript and settings.
//! Never stitch independently rewritten fragments or paste a live draft.
use crate::actions::ProcessedTranscription;
use crate::brand_dictionary::BrandEntry;
use crate::settings::AppSettings;
use crate::writing_profiles::WritingProfile;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

const QUIET: Duration = Duration::from_millis(700);
const MIN_START_INTERVAL: Duration = Duration::from_secs(3);

#[derive(Default)]
pub struct LiveCleanup(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    generation: u64,
    session: Option<Session>,
}

/// Focused comparison key containing only settings that affect cleanup output.
/// Avoids serializing API keys or unrelated settings every 200 ms.
#[derive(Debug, Clone, PartialEq, Eq)]
struct CleanupKey {
    post_process_enabled: bool,
    provider_id: String,
    provider_base_url: String,
    provider_model: String,
    writing_profile: WritingProfile,
    brand_dictionary_enabled: bool,
    brand_dictionary_entries: Vec<BrandEntry>,
    email_formatting_enabled: bool,
    number_formatting_enabled: bool,
    filler_word_removal_enabled: bool,
    custom_words: Vec<String>,
    selected_language: String,
}

impl CleanupKey {
    fn from_settings(settings: &AppSettings) -> Self {
        let provider_base_url = settings
            .active_post_process_provider()
            .map(|p| p.base_url.clone())
            .unwrap_or_default();
        let provider_model = settings
            .post_process_models
            .get(&settings.post_process_provider_id)
            .cloned()
            .unwrap_or_default();
        Self {
            post_process_enabled: settings.post_process_enabled,
            provider_id: settings.post_process_provider_id.clone(),
            provider_base_url,
            provider_model,
            writing_profile: settings.writing_profile.clone(),
            brand_dictionary_enabled: settings.brand_dictionary_enabled,
            brand_dictionary_entries: settings.brand_dictionary_entries.clone(),
            email_formatting_enabled: settings.email_formatting_enabled,
            number_formatting_enabled: settings.number_formatting_enabled,
            filler_word_removal_enabled: settings.filler_word_removal_enabled,
            custom_words: settings.custom_words.clone(),
            selected_language: settings.selected_language.clone(),
        }
    }
}

struct Session {
    settings: AppSettings,
    key: CleanupKey,
    latest: String,
    changed_at: Instant,
    job: Option<Job>,
    started: usize,
    last_started: Option<Instant>,
}

pub struct Job {
    input: String,
    key: CleanupKey,
    handle: Option<tauri::async_runtime::JoinHandle<ProcessedTranscription>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        if let Some(handle) = &self.handle {
            handle.abort();
        }
    }
}

impl Job {
    pub async fn result(mut self) -> Option<ProcessedTranscription> {
        // Await through a reference so cancellation of this future drops Job
        // and aborts its request instead of detaching it into the next dictation.
        let result = self.handle.as_mut()?.await.ok();
        self.handle.take();
        // A failed/guard-rejected cleanup is itself a valid fallback result.
        // Do not run a second 30-second request for the same failed draft.
        result
    }

    fn matches(&self, text: &str, key: &CleanupKey) -> bool {
        self.input == text && self.key == *key
    }
}

fn eligible(settings: &AppSettings) -> bool {
    if !settings.post_process_enabled || !settings.writing_profile.enabled {
        return false;
    }
    // Avoid extra cloud requests/charges and non-cancellable native inference.
    let Some(provider) = settings.active_post_process_provider() else {
        return false;
    };
    provider.id == "custom"
        && reqwest::Url::parse(&provider.base_url).is_ok_and(|url| {
            matches!(url.scheme(), "http" | "https")
                && matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
        })
}

fn ready(session: &Session, now: Instant) -> bool {
    session
        .last_started
        .is_none_or(|last| now.duration_since(last) >= MIN_START_INTERVAL)
        && session.latest.len() <= 8000
        && session.latest.len() >= 16
        && session.latest.split_whitespace().count() >= 3
        && now.duration_since(session.changed_at) >= QUIET
        && session
            .job
            .as_ref()
            .is_none_or(|job| job.input != session.latest)
}

pub fn begin(app: &AppHandle, settings: AppSettings) {
    let Some(state) = app.try_state::<LiveCleanup>() else {
        return;
    };
    let shared = Arc::clone(&state.0);
    let generation = {
        let Ok(mut state) = shared.lock() else {
            return;
        };
        state.generation = state.generation.wrapping_add(1);
        state.session = eligible(&settings).then(|| Session {
            key: CleanupKey::from_settings(&settings),
            settings,
            latest: String::new(),
            changed_at: Instant::now(),
            job: None,
            started: 0,
            last_started: None,
        });
        if state.session.is_none() {
            return;
        }
        state.generation
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let current_key = CleanupKey::from_settings(&crate::settings::get_settings(&app));
            let Ok(mut state) = shared.lock() else {
                return;
            };
            if state.generation != generation {
                return;
            }
            let Some(session) = state.session.as_mut() else {
                return;
            };
            if session.key != current_key {
                state.session = None;
                return;
            }
            if !ready(session, Instant::now()) {
                continue;
            }
            let input = session.latest.clone();
            let settings = session.settings.clone();
            let task_input = input.clone();
            log::debug!(
                "Live cleanup: starting draft {} ({} chars)",
                session.started + 1,
                input.len()
            );
            // Replacing session.job drops any obsolete in-flight job and aborts it.
            session.job = Some(Job {
                input,
                key: session.key.clone(),
                handle: Some(tauri::async_runtime::spawn(async move {
                    crate::actions::process_output_with_settings(&settings, &task_input, true).await
                })),
            });
            session.started = session.started.saturating_add(1);
            session.last_started = Some(Instant::now());
        }
    });
}

pub fn update(app: &AppHandle, text: &str, settings: &AppSettings) {
    let Some(state) = app.try_state::<LiveCleanup>() else {
        return;
    };
    let Ok(mut state) = state.0.lock() else {
        return;
    };
    let Some(session) = state.session.as_mut() else {
        return;
    };
    if session.key != CleanupKey::from_settings(settings) {
        state.session = None;
        return;
    }
    if session.latest != text {
        session.latest = text.to_string();
        session.changed_at = Instant::now();
    }
}

pub fn take(app: &AppHandle, final_text: &str, settings: &AppSettings) -> Option<Job> {
    let state = app.try_state::<LiveCleanup>()?;
    let mut state = state.0.lock().ok()?;
    state.generation = state.generation.wrapping_add(1);
    let mut session = state.session.take()?;
    let job = session.job.take()?;
    if job.matches(final_text, &CleanupKey::from_settings(settings)) {
        log::debug!(
            "Live cleanup: reusing exact final draft (ready={})",
            job.handle.as_ref().is_some_and(|h| h.inner().is_finished())
        );
        Some(job)
    } else {
        log::debug!("Live cleanup: draft changed; using final cleanup");
        None // Dropping Job cancels obsolete inference.
    }
}

pub fn cancel(app: &AppHandle) {
    if let Some(state) = app.try_state::<LiveCleanup>() {
        if let Ok(mut state) = state.0.lock() {
            state.generation = state.generation.wrapping_add(1);
            state.session = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_key() -> CleanupKey {
        CleanupKey::from_settings(&crate::settings::get_default_settings())
    }

    #[test]
    fn exact_final_text_and_settings_are_required() {
        let key = default_key();
        let job = Job {
            input: "Send to jane211@gmail.com".into(),
            key: key.clone(),
            handle: None,
        };
        assert!(job.matches("Send to jane211@gmail.com", &key));
        for text in [
            " Send to jane211@gmail.com ",
            "Send to jane21@gmail.com",
            "Send to jane211@gmail.com and Sam",
            "Send to Jane211@gmail.com",
            "Send to jane211@gmail.com.",
        ] {
            assert!(!job.matches(text, &key));
        }
        let mut changed_settings = crate::settings::get_default_settings();
        changed_settings.email_formatting_enabled = !changed_settings.email_formatting_enabled;
        assert!(!job.matches(&job.input, &CleanupKey::from_settings(&changed_settings)));
    }

    #[test]
    fn disabled_profiles_and_remote_providers_never_speculate() {
        let mut settings = crate::settings::get_default_settings();
        assert!(!eligible(&settings));
        settings.post_process_enabled = true;
        settings.writing_profile.enabled = true;
        settings.post_process_provider_id = "custom".into();
        let mut custom = settings.post_process_providers[0].clone();
        custom.id = "custom".into();
        settings.post_process_providers.push(custom);
        let provider = settings.post_process_providers.last_mut().unwrap();
        provider.base_url = "http://127.0.0.1:11434/v1".into();
        assert!(eligible(&settings));
        for url in [
            "https://example.com/v1",
            "http://localhost.example.com",
            "file://localhost/a",
            "http://127.0.0.1.evil.com/v1",
        ] {
            settings
                .post_process_providers
                .iter_mut()
                .find(|p| p.id == "custom")
                .unwrap()
                .base_url = url.into();
            assert!(!eligible(&settings));
        }
    }

    #[test]
    fn drafts_are_debounced_rate_limited_and_replace_stale_inflight_jobs() {
        let now = Instant::now();
        let settings = crate::settings::get_default_settings();
        let mut session = Session {
            key: CleanupKey::from_settings(&settings),
            settings,
            latest: "Order groceries from Blinkit".into(),
            changed_at: now,
            job: None,
            started: 0,
            last_started: None,
        };
        assert!(!ready(&session, now));
        assert!(ready(&session, now + QUIET));
        session.job = Some(Job {
            input: session.latest.clone(),
            key: session.key.clone(),
            handle: None,
        });
        assert!(!ready(&session, now + QUIET));
        session.latest.push_str(" and bring a blanket");
        assert!(ready(&session, now + QUIET));
        // A long recording must still prepare recent drafts after job 24.
        session.started = 24;
        assert!(ready(&session, now + QUIET));
        session.last_started = Some(now);
        assert!(!ready(&session, now + QUIET));
        assert!(ready(&session, now + MIN_START_INTERVAL));
    }

    #[test]
    fn obsolete_and_cancelled_waits_abort_their_requests() {
        use std::sync::atomic::{AtomicBool, Ordering};
        struct Dropped(Arc<AtomicBool>);
        impl Drop for Dropped {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        tauri::async_runtime::block_on(async {
            for cancel_wait in [false, true] {
                let dropped = Arc::new(AtomicBool::new(false));
                let guard = Dropped(Arc::clone(&dropped));
                let (started_tx, started_rx) = tokio::sync::oneshot::channel();
                let handle = tauri::async_runtime::spawn(async move {
                    let _guard = guard;
                    let _ = started_tx.send(());
                    std::future::pending::<ProcessedTranscription>().await
                });
                started_rx.await.unwrap();
                let key = default_key();
                let job = Job {
                    input: "Old draft".into(),
                    key: key.clone(),
                    handle: Some(handle),
                };
                if cancel_wait {
                    // Simulate Escape while final output is awaiting a draft.
                    assert!(
                        tokio::time::timeout(Duration::from_millis(10), job.result())
                            .await
                            .is_err()
                    );
                } else {
                    // A revised final transcript must dispose of its stale job.
                    assert!(!job.matches("Revised final draft", &key));
                    drop(job);
                }
                tokio::time::timeout(Duration::from_secs(1), async {
                    while !dropped.load(Ordering::SeqCst) {
                        tokio::task::yield_now().await;
                    }
                })
                .await
                .unwrap();
            }
        });
    }

    #[test]
    fn matching_inflight_result_is_awaited_and_failure_is_not_retried() {
        tauri::async_runtime::block_on(async {
            let handle = tauri::async_runtime::spawn(async {
                tokio::time::sleep(Duration::from_millis(10)).await;
                ProcessedTranscription {
                    final_text: "Original fallback".into(),
                    post_processed_text: None,
                    post_process_prompt: None,
                }
            });
            let key = default_key();
            let job = Job {
                input: "Original fallback".into(),
                key: key.clone(),
                handle: Some(handle),
            };
            assert!(job.matches("Original fallback", &key));
            let result = job.result().await.unwrap();
            assert_eq!(result.final_text, "Original fallback");
            assert!(result.post_processed_text.is_none());
        });
    }
}
