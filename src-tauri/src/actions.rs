#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
use crate::apple_intelligence;
use crate::audio_feedback::{play_feedback_sound, play_feedback_sound_blocking, SoundType};
use crate::audio_toolkit::{is_microphone_access_denied, is_no_input_device_error, VadPolicy};
use crate::managers::audio::AudioRecordingManager;
use crate::managers::history::HistoryManager;
use crate::managers::model::ModelManager;
use crate::managers::transcription::StreamWorkKind;
use crate::managers::transcription::TranscriptionManager;
use crate::settings::{get_settings, AppSettings, OverlayStyle, APPLE_INTELLIGENCE_PROVIDER_ID};
use crate::shortcut;
use crate::tray::{set_tray_state, TrayIconState};
use crate::utils::{
    self, show_processing_overlay, show_recording_overlay, show_transcribing_overlay,
};
use crate::TranscriptionCoordinator;
use log::{debug, error, warn};
use once_cell::sync::Lazy;
use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::Manager;
use tauri::{AppHandle, Emitter};

const CANCELLATION_POLL_INTERVAL: Duration = Duration::from_millis(25);
const CLEANUP_TIMEOUT: Duration = Duration::from_secs(5);
// Local writing models may need to load and read the shared English rules.
// Keep the legacy cleanup deadline unchanged; the opt-in trial is bounded too.
const PROFILE_CLEANUP_TIMEOUT: Duration = Duration::from_secs(30);
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
static APPLE_CLEANUP_SLOT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

#[derive(Clone, serde::Serialize)]
struct RecordingErrorEvent {
    error_type: String,
    detail: Option<String>,
}

/// Drop guard that finishes the transcription pipeline, including immediate
/// model unloading on early exits.
struct FinishGuard(AppHandle, Arc<TranscriptionManager>);
impl Drop for FinishGuard {
    fn drop(&mut self) {
        crate::live_cleanup::cancel(&self.0);
        self.1.maybe_unload_immediately("transcription session");
        if let Some(c) = self.0.try_state::<TranscriptionCoordinator>() {
            c.notify_processing_finished();
        }
        // The pipeline just freed its large transient buffers (captured PCM,
        // WAV copy, engine scratch); hand the cached pages back to the OS so
        // they don't sit in malloc arenas until they get swapped out (#1792).
        crate::memory::trim_freed_memory();
    }
}

// Shortcut Action Trait
pub trait ShortcutAction: Send + Sync {
    fn start(&self, app: &AppHandle, binding_id: &str, shortcut_str: &str);
    fn stop(&self, app: &AppHandle, binding_id: &str, shortcut_str: &str);
}

// Transcribe Action
struct TranscribeAction {
    post_process: bool,
}

/// Field name for structured output JSON schema
const TRANSCRIPTION_FIELD: &str = "transcription";

/// Strip invisible Unicode characters that some LLMs may insert
fn strip_invisible_chars(s: &str) -> String {
    s.replace(['\u{200B}', '\u{200C}', '\u{200D}', '\u{FEFF}'], "")
}

/// Strip a leading `<think>...</think>` block. Some endpoints can't disable
/// reasoning, and some local servers put the reasoning text into `content`
/// instead of a separate field — without this the user would get the model's
/// chain of thought pasted along with the cleaned transcription.
fn strip_think_block(s: &str) -> &str {
    if let Some(rest) = s.trim_start().strip_prefix("<think>") {
        if let Some(end) = rest.find("</think>") {
            return rest[end + "</think>".len()..].trim_start();
        }
    }
    s
}

/// Build a system prompt from the user's prompt template.
/// Removes `${output}` placeholder since the transcription is sent as the user message.
fn build_system_prompt(prompt_template: &str) -> String {
    prompt_template.replace("${output}", "").trim().to_string()
}

/// Returns `true` when a transcription has no meaningful content to
/// post-process (empty or whitespace-only). Used to skip the post-processing
/// LLM call when nothing was actually transcribed, which would otherwise make
/// the model reply with an error message such as "you need to provide the
/// transcription".
fn is_blank_transcription(transcription: &str) -> bool {
    transcription.trim().is_empty()
}

async fn complete_unless_cancelled<F, C>(operation: F, is_cancelled: C) -> Option<F::Output>
where
    F: Future,
    C: Fn() -> bool,
{
    tokio::pin!(operation);

    loop {
        if is_cancelled() {
            return None;
        }

        if let Ok(result) =
            tokio::time::timeout(CANCELLATION_POLL_INTERVAL, operation.as_mut()).await
        {
            return Some(result);
        }
    }
}

fn should_use_streaming_overlay(style: OverlayStyle, is_streaming: bool) -> bool {
    style == OverlayStyle::Live && is_streaming
}

async fn post_process_transcription(settings: &AppSettings, transcription: &str) -> Option<String> {
    if is_blank_transcription(transcription) {
        debug!("Post-processing skipped because the transcription is empty");
        return None;
    }

    let provider = match settings.active_post_process_provider().cloned() {
        Some(provider) => provider,
        None => {
            debug!("Post-processing enabled but no provider is selected");
            return None;
        }
    };

    let model = settings
        .post_process_models
        .get(&provider.id)
        .cloned()
        .unwrap_or_default();

    if model.trim().is_empty() {
        debug!(
            "Post-processing skipped because provider '{}' has no model configured",
            provider.id
        );
        return None;
    }

    let prompt = crate::writing_profiles::effective_prompt(settings)?;

    if prompt.trim().is_empty() {
        debug!("Post-processing skipped because the selected prompt is empty");
        return None;
    }

    debug!(
        "Starting LLM post-processing with provider '{}' (model: {})",
        provider.id, model
    );

    let api_key = settings
        .post_process_api_keys
        .get(&provider.id)
        .cloned()
        .unwrap_or_default();
    if api_key.trim().is_empty()
        && !matches!(
            provider.id.as_str(),
            "custom" | APPLE_INTELLIGENCE_PROVIDER_ID
        )
    {
        debug!("Cleanup skipped because its provider has no API key");
        return None;
    }

    // Ask these providers to skip reasoning/thinking — post-processing rarely
    // benefits from it and it adds seconds of latency. llm_client picks the
    // field the endpoint understands and retries without it if rejected.
    let disable_reasoning = matches!(provider.id.as_str(), "custom" | "openrouter");

    if provider.supports_structured_output {
        debug!("Using structured outputs for provider '{}'", provider.id);

        let system_prompt = if settings.writing_profile.enabled {
            prompt.clone()
        } else {
            build_system_prompt(&prompt)
        };
        let user_content = transcription.to_string();

        // Handle Apple Intelligence separately since it uses native Swift APIs
        if provider.id == APPLE_INTELLIGENCE_PROVIDER_ID {
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            {
                if !apple_intelligence::check_apple_intelligence_availability() {
                    debug!(
                        "Apple Intelligence selected but not currently available on this device"
                    );
                    return None;
                }

                let token_limit = model.trim().parse::<i32>().unwrap_or(0);
                // The Swift bridge blocks while its model runs. Keep that work
                // off the async runtime so cancellation and the deadline can run.
                // A timed-out call can still be running, so allow one at a time.
                let Ok(permit) = APPLE_CLEANUP_SLOT.try_acquire() else {
                    return None;
                };
                return match tauri::async_runtime::spawn_blocking(move || {
                    let _permit = permit;
                    apple_intelligence::process_text_with_system_prompt(
                        &system_prompt,
                        &user_content,
                        token_limit,
                    )
                })
                .await
                {
                    Ok(Ok(result)) => Some(strip_invisible_chars(&result)),
                    Ok(Err(err)) => {
                        error!("Apple Intelligence post-processing failed: {}", err);
                        None
                    }
                    Err(err) => {
                        error!("Apple Intelligence cleanup task failed: {}", err);
                        None
                    }
                };
            }

            #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
            {
                debug!("Apple Intelligence provider selected on unsupported platform");
                return None;
            }
        }

        // Define JSON schema for transcription output
        let json_schema = serde_json::json!({
            "type": "object",
            "properties": {
                (TRANSCRIPTION_FIELD): {
                    "type": "string",
                    "description": "The cleaned and processed transcription text"
                }
            },
            "required": [TRANSCRIPTION_FIELD],
            "additionalProperties": false
        });

        match crate::llm_client::send_chat_completion_with_schema(
            &provider,
            api_key.clone(),
            &model,
            user_content,
            Some(system_prompt),
            Some(json_schema),
            disable_reasoning,
        )
        .await
        {
            Ok(Some(content)) => {
                // Parse the JSON response to extract the transcription field
                let content = strip_think_block(&content);
                match serde_json::from_str::<serde_json::Value>(content) {
                    Ok(json) => {
                        if let Some(transcription_value) =
                            json.get(TRANSCRIPTION_FIELD).and_then(|t| t.as_str())
                        {
                            let result = strip_invisible_chars(transcription_value);
                            debug!(
                                "Structured output post-processing succeeded for provider '{}'. Output length: {} chars",
                                provider.id,
                                result.len()
                            );
                            return Some(result);
                        } else {
                            error!("Structured output response missing 'transcription' field");
                            return None;
                        }
                    }
                    Err(e) => {
                        error!("Failed to parse structured output JSON: {}", e);
                        return None;
                    }
                }
            }
            Ok(None) => {
                error!("LLM API response has no content");
                return None;
            }
            Err(e) => {
                warn!(
                    "Structured output failed for provider '{}': {}. Falling back to legacy mode.",
                    provider.id, e
                );
                // Fall through to legacy mode below
            }
        }
    }

    // Legacy mode: Replace ${output} variable in the prompt with the actual text
    let processed_prompt = crate::writing_profiles::legacy_prompt(
        &prompt,
        transcription,
        settings.writing_profile.enabled,
    );
    debug!("Processed prompt length: {} chars", processed_prompt.len());

    match crate::llm_client::send_chat_completion(
        &provider,
        api_key,
        &model,
        processed_prompt,
        disable_reasoning,
    )
    .await
    {
        Ok(Some(content)) => {
            let content = strip_invisible_chars(strip_think_block(&content));
            debug!(
                "LLM post-processing succeeded for provider '{}'. Output length: {} chars",
                provider.id,
                content.len()
            );
            Some(content)
        }
        Ok(None) => {
            error!("LLM API response has no content");
            None
        }
        Err(e) => {
            error!(
                "LLM post-processing failed for provider '{}': {}. Falling back to original transcription.",
                provider.id,
                e
            );
            None
        }
    }
}

pub(crate) struct ProcessedTranscription {
    pub final_text: String,
    pub post_processed_text: Option<String>,
    pub post_process_prompt: Option<String>,
}

async fn finish_cleanup(
    transcription: &str,
    cleanup: impl Future<Output = Option<String>>,
    timeout: Duration,
) -> ProcessedTranscription {
    let post_processed_text = match tokio::time::timeout(timeout, cleanup).await {
        Ok(text) => text.filter(|text| !is_blank_transcription(text)),
        Err(_) => {
            warn!("Cleanup timed out. Falling back to original transcription.");
            None
        }
    };

    ProcessedTranscription {
        final_text: post_processed_text
            .clone()
            .unwrap_or_else(|| transcription.to_string()),
        post_processed_text,
        post_process_prompt: None,
    }
}

/// The enabled profile is the trial's opt-in grammar path for both shortcuts.
fn should_process_output(settings: &AppSettings, requested: bool) -> bool {
    requested || (settings.post_process_enabled && settings.writing_profile.enabled)
}

pub(crate) async fn process_transcription_output(
    app: &AppHandle,
    transcription: &str,
    post_process: bool,
) -> ProcessedTranscription {
    let settings = get_settings(app);
    let mut result = process_output_with_settings(&settings, transcription, post_process).await;
    result.final_text = crate::correction_memory::apply(app, &result.final_text);
    if let Some(text) = result.post_processed_text.as_mut() {
        *text = result.final_text.clone();
    }
    result
}

pub(crate) async fn process_output_with_settings(
    settings: &AppSettings,
    transcription: &str,
    post_process: bool,
) -> ProcessedTranscription {
    let prepared = prepare_transcription(transcription, settings);
    let result = process_prepared_output(
        settings,
        &prepared,
        should_process_output(settings, post_process),
    )
    .await;
    finish_brand_output(
        result,
        &prepared,
        settings.brand_dictionary_enabled,
        &settings.brand_dictionary_entries,
    )
}

pub(crate) async fn process_live_output(
    app: &AppHandle,
    transcription: &str,
    post_process: bool,
) -> ProcessedTranscription {
    let settings = get_settings(app);
    let cached = crate::live_cleanup::take(app, transcription, &settings);
    let mut result = if let Some(job) = cached {
        match job.result().await {
            Some(result) => result,
            None => process_output_with_settings(&settings, transcription, post_process).await,
        }
    } else {
        process_output_with_settings(&settings, transcription, post_process).await
    };
    result.final_text = crate::correction_memory::apply(app, &result.final_text);
    if let Some(text) = result.post_processed_text.as_mut() {
        *text = result.final_text.clone();
    }
    result
}

fn prepare_transcription(transcription: &str, settings: &AppSettings) -> String {
    let brands = crate::brand_dictionary::format(
        transcription,
        settings.brand_dictionary_enabled,
        &settings.brand_dictionary_entries,
    );
    // Resolve clear spoken addresses before the model sees them. The existing
    // protected-text checks can then reject any cleanup that changes digits,
    // spelling or domain. Do not apply the blanket number setting to prose here.
    crate::formatting::format_transcript(&brands, false, settings.email_formatting_enabled)
}

fn finish_brand_output(
    mut result: ProcessedTranscription,
    prepared: &str,
    enabled: bool,
    entries: &[crate::brand_dictionary::BrandEntry],
) -> ProcessedTranscription {
    if !enabled || entries.is_empty() {
        return result;
    }
    let candidate = crate::brand_dictionary::format(&result.final_text, true, entries);
    if crate::brand_dictionary::cleanup_preserves_dictionary(prepared, &candidate, entries) {
        result.final_text = candidate.clone();
        if let Some(text) = result.post_processed_text.as_mut() {
            *text = candidate;
        }
    } else {
        result.final_text = prepared.to_string();
        result.post_processed_text = None;
        result.post_process_prompt = None;
    }
    result
}

async fn process_prepared_output(
    settings: &AppSettings,
    transcription: &str,
    post_process: bool,
) -> ProcessedTranscription {
    if !post_process {
        return ProcessedTranscription {
            final_text: crate::formatting::format_transcript(
                transcription,
                settings.number_formatting_enabled,
                settings.email_formatting_enabled,
            ),
            post_processed_text: None,
            post_process_prompt: None,
        };
    }

    if settings.post_process_enabled && settings.writing_profile.enabled {
        if let Some(email) = crate::formatting::standalone_email(transcription) {
            return ProcessedTranscription {
                final_text: email.clone(),
                post_processed_text: Some(email),
                post_process_prompt: None,
            };
        }
    }

    let cleanup = async {
        if settings.post_process_enabled {
            post_process_transcription(settings, transcription).await
        } else {
            None
        }
    };
    let deadline = if settings.writing_profile.enabled {
        PROFILE_CLEANUP_TIMEOUT
    } else {
        CLEANUP_TIMEOUT
    };
    let mut result = finish_cleanup(transcription, cleanup, deadline).await;
    if settings.writing_profile.enabled {
        return finish_profile_output(result, transcription, &settings.writing_profile);
    }
    if result.post_processed_text.is_some() {
        result.post_process_prompt = crate::writing_profiles::effective_prompt(settings);
    }
    // Cleanup providers can spell digits out again. Apply the user's local
    // formatting preference last, including when cleanup falls back or times out.
    apply_output_formatting(
        result,
        settings.number_formatting_enabled,
        settings.email_formatting_enabled,
    )
}

fn finish_profile_output(
    mut result: ProcessedTranscription,
    original: &str,
    profile: &crate::writing_profiles::WritingProfile,
) -> ProcessedTranscription {
    // A profile already controls number/email style. Never run the blanket
    // digit formatter after it or mutate the exact original on failure.
    if result.post_processed_text.is_some()
        && crate::writing_profiles::preserves_protected_text(original, &result.final_text)
    {
        result.final_text =
            crate::writing_profiles::finish_sentence_punctuation(&result.final_text);
        result.post_processed_text = Some(result.final_text.clone());
        result.post_process_prompt = Some(profile.prompt());
    } else {
        result.final_text = original.to_string();
        result.post_processed_text = None;
        result.post_process_prompt = None;
    }
    result
}

fn apply_output_formatting(
    mut result: ProcessedTranscription,
    numbers: bool,
    emails: bool,
) -> ProcessedTranscription {
    result.final_text = crate::formatting::format_transcript(&result.final_text, numbers, emails);
    if let Some(text) = result.post_processed_text.as_mut() {
        *text = crate::formatting::format_transcript(text, numbers, emails);
    }
    result
}

impl ShortcutAction for TranscribeAction {
    fn start(&self, app: &AppHandle, binding_id: &str, _shortcut_str: &str) {
        if app.state::<crate::CliArgs>().profile_settings {
            return; // Text-preview mode never starts a recording.
        }
        let start_time = Instant::now();
        debug!("TranscribeAction::start called for binding: {}", binding_id);

        // Load model in the background
        let tm = app.state::<Arc<TranscriptionManager>>();
        let rm = app.state::<Arc<AudioRecordingManager>>();

        // Load ASR model and VAD model in parallel
        let kickoff_started = Instant::now();
        tm.initiate_model_load();
        let rm_clone = Arc::clone(&rm);
        std::thread::spawn(move || {
            if let Err(e) = rm_clone.preload_vad() {
                debug!("VAD pre-load failed: {}", e);
            }
        });
        let kickoff_elapsed = kickoff_started.elapsed();

        // Don't open the mic if nothing can transcribe the recording; the load
        // kicked off above fails and reports why.
        if !tm.is_model_loaded() {
            let selected_model = get_settings(app).selected_model;
            if let Err(e) = app
                .state::<Arc<ModelManager>>()
                .get_model_path(&selected_model)
            {
                warn!("Not starting recording: no model can transcribe it ({})", e);
                return;
            }
        }

        let binding_id = binding_id.to_string();
        let tray_started = Instant::now();
        set_tray_state(app, TrayIconState::Recording);
        let tray_elapsed = tray_started.elapsed();

        // Get the microphone mode to determine audio feedback timing
        let plan_started = Instant::now();
        let settings = get_settings(app);
        let is_always_on = settings.always_on_microphone;

        let selected_model_info = app
            .state::<Arc<ModelManager>>()
            .get_model_info(&settings.selected_model);

        // Use the app-facing model capability as the single pre-recording source
        // for live streaming decisions. Unknown support is represented as false
        // until the model registry is updated by discovery or runtime load.
        let model_supports_streaming = selected_model_info
            .as_ref()
            .map(|m| m.supports_streaming)
            .unwrap_or(false);
        let vad_policy = if !settings.vad_enabled {
            VadPolicy::Disabled
        } else if model_supports_streaming {
            VadPolicy::Streaming
        } else {
            VadPolicy::Offline
        };
        if model_supports_streaming {
            crate::live_cleanup::begin(app, settings.clone());
            tm.start_stream();
        } else {
            crate::live_cleanup::cancel(app);
        }
        let plan_elapsed = plan_started.elapsed();

        // Sizing the overlay follows the same advertised capability. A model that
        // doesn't stream (or whose capability is not known yet) gets the compact
        // pill instead of an oversized transparent live window.
        let overlay_started = Instant::now();
        match settings.overlay_style {
            OverlayStyle::Live if model_supports_streaming => utils::show_streaming_overlay(app),
            OverlayStyle::Live | OverlayStyle::Minimal => show_recording_overlay(app),
            OverlayStyle::None => {} // show_overlay_state no-ops on None anyway
        }
        // Everything above runs before capture can begin, so each span here is
        // added keypress->capture latency.
        debug!(
            "start-path pre-recording steps: model_kickoff={:?} tray={:?} settings+stream_plan={:?} overlay={:?}",
            kickoff_elapsed,
            tray_elapsed,
            plan_elapsed,
            overlay_started.elapsed()
        );
        debug!("Microphone mode - always_on: {}", is_always_on);

        let mut recording_error: Option<String> = None;
        let recording_start_time = Instant::now();
        match rm.try_start_recording(&binding_id, vad_policy) {
            Ok(readiness) => {
                debug!(
                    "Recording request accepted in {:?}; waiting for first microphone samples",
                    recording_start_time.elapsed()
                );
                let generation = readiness.generation();
                let app_clone = app.clone();
                let rm_clone = Arc::clone(&rm);
                std::thread::spawn(move || {
                    if !readiness.wait() {
                        debug!("Microphone readiness wait ended without receiving samples");
                        return;
                    }

                    // Development-only preview hook for evaluating the brief
                    // arming animation on hardware that normally starts too fast
                    // to make it visible.
                    #[cfg(debug_assertions)]
                    if let Ok(delay_ms) = std::env::var("HANDY_DEBUG_MIC_READY_DELAY_MS")
                        .unwrap_or_default()
                        .parse::<u64>()
                    {
                        let delay_ms = delay_ms.min(10_000);
                        if delay_ms > 0 {
                            debug!("Delaying microphone-ready cue by {delay_ms}ms for UI preview");
                            std::thread::sleep(Duration::from_millis(delay_ms));
                        }
                    }

                    if !rm_clone.is_recording_readiness_current(generation) {
                        debug!("Microphone became ready for an inactive recording");
                        return;
                    }

                    debug!("Microphone is receiving samples; recording is ready");
                    utils::emit_recording_ready(&app_clone);

                    // The start chime is a readiness cue, so it must follow the
                    // first real input callback rather than Stream::play() or a
                    // fixed delay. The helper returns immediately when feedback
                    // is disabled; mute still follows the same readiness point.
                    if rm_clone.is_recording_readiness_current(generation) {
                        play_feedback_sound_blocking(&app_clone, SoundType::Start);
                    }
                    if rm_clone.is_recording_readiness_current(generation) {
                        rm_clone.apply_mute();
                    }
                });
            }
            Err(e) => {
                debug!("Failed to start recording: {}", e);
                recording_error = Some(e);
            }
        }

        if recording_error.is_none() {
            // Dynamically register the cancel shortcut in a separate task to avoid deadlock
            shortcut::register_cancel_shortcut(app);
        } else {
            // Starting failed (for example due to blocked microphone permissions).
            // Revert UI state so we don't stay stuck in the recording overlay.
            tm.cancel_stream();
            utils::hide_recording_overlay(app);
            set_tray_state(app, TrayIconState::Idle);
            if let Some(err) = recording_error {
                let error_type = if is_microphone_access_denied(&err) {
                    "microphone_permission_denied"
                } else if is_no_input_device_error(&err) {
                    "no_input_device"
                } else {
                    "unknown"
                };
                let _ = app.emit(
                    "recording-error",
                    RecordingErrorEvent {
                        error_type: error_type.to_string(),
                        detail: Some(err),
                    },
                );
            }
        }

        debug!(
            "TranscribeAction::start completed in {:?}",
            start_time.elapsed()
        );
    }

    fn stop(&self, app: &AppHandle, binding_id: &str, _shortcut_str: &str) {
        // Prevent a slow microphone from emitting a ready event or start chime
        // after the user has already requested stop.
        app.state::<Arc<AudioRecordingManager>>()
            .invalidate_recording_readiness();

        // Unregister the cancel shortcut when transcription stops
        shortcut::unregister_cancel_shortcut(app);

        let stop_time = Instant::now();
        debug!("TranscribeAction::stop called for binding: {}", binding_id);

        let ah = app.clone();
        let rm = Arc::clone(&app.state::<Arc<AudioRecordingManager>>());
        let tm = Arc::clone(&app.state::<Arc<TranscriptionManager>>());
        let hm = Arc::clone(&app.state::<Arc<HistoryManager>>());

        set_tray_state(app, TrayIconState::Transcribing);
        // Stop should give immediate visual feedback. Live streaming can keep
        // the larger panel, but it still switches from listening to a working
        // spinner while the stream finalizes. Non-streaming paths use the
        // compact transcribing pill (None no-ops in show_*).
        let style = get_settings(app).overlay_style;
        // Capture this before finalizing the stream so every later working state
        // targets the same overlay that was shown for this transcription.
        let use_streaming_overlay = should_use_streaming_overlay(style, tm.is_streaming());
        if use_streaming_overlay {
            tm.emit_stream_working(StreamWorkKind::Transcribing);
        } else {
            show_transcribing_overlay(app);
        }

        // Unmute before playing audio feedback so the stop sound is audible
        rm.remove_mute();

        // Play audio feedback for recording stop
        play_feedback_sound(app, SoundType::Stop);

        let binding_id = binding_id.to_string(); // Clone binding_id for the async task
        let post_process = should_process_output(&get_settings(app), self.post_process);
        let cancel_generation = rm.cancel_generation();

        tauri::async_runtime::spawn(async move {
            let _guard = FinishGuard(ah.clone(), Arc::clone(&tm));
            debug!(
                "Starting async transcription task for binding: {}",
                binding_id
            );

            let stop_recording_time = Instant::now();
            if let Some(samples) = rm.stop_recording(&binding_id, cancel_generation) {
                debug!(
                    "Recording stopped and samples retrieved in {:?}, sample count: {}",
                    stop_recording_time.elapsed(),
                    samples.len()
                );

                if rm.was_cancelled_since(cancel_generation) {
                    debug!("Transcription operation cancelled after recording stop");
                    tm.cancel_stream();
                    utils::hide_recording_overlay(&ah);
                    set_tray_state(&ah, TrayIconState::Idle);
                    return;
                }

                if samples.is_empty() {
                    debug!("Recording produced no audio samples; skipping persistence");
                    // Tear down any streaming worker so its channel doesn't leak
                    // and block the next start_stream.
                    tm.cancel_stream();
                    utils::hide_recording_overlay(&ah);
                    set_tray_state(&ah, TrayIconState::Idle);
                } else {
                    // Save WAV concurrently with transcription
                    let sample_count = samples.len();
                    let file_name = format!("handy-{}.wav", chrono::Utc::now().timestamp());
                    let wav_path = hm.recordings_dir().join(&file_name);
                    let wav_path_for_verify = wav_path.clone();
                    let samples_for_wav = samples.clone();
                    let wav_handle = tauri::async_runtime::spawn_blocking(move || {
                        crate::audio_toolkit::save_wav_file(&wav_path, &samples_for_wav)
                    });

                    // Transcribe concurrently with WAV save. If a live stream was
                    // running, finalize it and use its text (all audio was already
                    // fed to the stream); otherwise batch-transcribe the samples.
                    let transcription_time = Instant::now();
                    let transcription_result = match tm.finalize_stream() {
                        // A finalized stream with usable text wins. An empty result
                        // (no active stream, produced nothing, or a finalize error
                        // after the engine was returned) falls back to a full batch
                        // transcription of the same audio. A finalize timeout is
                        // surfaced instead — the worker may still hold the engine,
                        // so a batch fallback would contend with it.
                        Ok(Some(text)) if !text.trim().is_empty() => Ok(text),
                        Ok(_) => tm.transcribe(samples),
                        Err(err) => Err(err),
                    };

                    // Await WAV save and verify
                    let wav_saved = match wav_handle.await {
                        Ok(Ok(())) => {
                            match crate::audio_toolkit::verify_wav_file(
                                &wav_path_for_verify,
                                sample_count,
                            ) {
                                Ok(()) => true,
                                Err(e) => {
                                    error!("WAV verification failed: {}", e);
                                    false
                                }
                            }
                        }
                        Ok(Err(e)) => {
                            error!("Failed to save WAV file: {}", e);
                            false
                        }
                        Err(e) => {
                            error!("WAV save task panicked: {}", e);
                            false
                        }
                    };

                    if rm.was_cancelled_since(cancel_generation) {
                        debug!("Transcription operation cancelled before output handling");
                        utils::hide_recording_overlay(&ah);
                        set_tray_state(&ah, TrayIconState::Idle);
                        return;
                    }

                    match transcription_result {
                        Ok(transcription) => {
                            debug!(
                                "Transcription completed in {:?}: '{}'",
                                transcription_time.elapsed(),
                                utils::redact_text(&transcription)
                            );

                            if post_process {
                                if use_streaming_overlay {
                                    tm.emit_stream_working(StreamWorkKind::Polishing);
                                } else {
                                    show_processing_overlay(&ah);
                                }
                            }
                            let Some(processed) = complete_unless_cancelled(
                                process_live_output(&ah, &transcription, post_process),
                                || rm.was_cancelled_since(cancel_generation),
                            )
                            .await
                            else {
                                debug!("Transcription operation cancelled during output handling");
                                utils::hide_recording_overlay(&ah);
                                set_tray_state(&ah, TrayIconState::Idle);
                                return;
                            };

                            if rm.was_cancelled_since(cancel_generation) {
                                debug!("Transcription operation cancelled before paste");
                                utils::hide_recording_overlay(&ah);
                                set_tray_state(&ah, TrayIconState::Idle);
                                return;
                            }

                            // Save to history if WAV was saved
                            if wav_saved {
                                if let Err(err) = hm.save_entry(
                                    file_name,
                                    transcription,
                                    post_process,
                                    processed.post_processed_text.clone(),
                                    processed.post_process_prompt.clone(),
                                ) {
                                    error!("Failed to save history entry: {}", err);
                                }
                            }

                            if processed.final_text.is_empty() {
                                utils::hide_recording_overlay(&ah);
                                set_tray_state(&ah, TrayIconState::Idle);
                            } else {
                                let ah_clone = ah.clone();
                                let paste_time = Instant::now();
                                let final_text = processed.final_text;
                                let rm_for_paste = Arc::clone(&rm);
                                ah.run_on_main_thread(move || {
                                    if rm_for_paste.was_cancelled_since(cancel_generation) {
                                        debug!("Transcription operation cancelled before paste");
                                        utils::hide_recording_overlay(&ah_clone);
                                        set_tray_state(&ah_clone, TrayIconState::Idle);
                                        return;
                                    }

                                    match utils::paste(final_text, ah_clone.clone()) {
                                        Ok(()) => debug!(
                                            "Text pasted successfully in {:?}",
                                            paste_time.elapsed()
                                        ),
                                        Err(e) => {
                                            error!("Failed to paste transcription: {}", e);
                                            let _ = ah_clone.emit("paste-error", ());
                                        }
                                    }
                                    utils::hide_recording_overlay(&ah_clone);
                                    set_tray_state(&ah_clone, TrayIconState::Idle);
                                })
                                .unwrap_or_else(|e| {
                                    error!("Failed to run paste on main thread: {:?}", e);
                                    utils::hide_recording_overlay(&ah);
                                    set_tray_state(&ah, TrayIconState::Idle);
                                });
                            }
                        }
                        Err(err) => {
                            if rm.was_cancelled_since(cancel_generation) {
                                debug!(
                                    "Transcription operation cancelled after transcription error"
                                );
                                utils::hide_recording_overlay(&ah);
                                set_tray_state(&ah, TrayIconState::Idle);
                                return;
                            }

                            error!("Transcription failed: {}", err);
                            // Surface the failure to the UI (toast). The full
                            // message is also in handy.log via the line above.
                            let _ = ah.emit("transcription-error", err.to_string());
                            // Save entry with empty text so user can retry
                            if wav_saved {
                                if let Err(save_err) = hm.save_entry(
                                    file_name,
                                    String::new(),
                                    post_process,
                                    None,
                                    None,
                                ) {
                                    error!("Failed to save failed history entry: {}", save_err);
                                }
                            }
                            utils::hide_recording_overlay(&ah);
                            set_tray_state(&ah, TrayIconState::Idle);
                        }
                    }
                }
            } else {
                debug!("No samples retrieved from recording stop");
                // Tear down any streaming worker so its channel doesn't leak.
                tm.cancel_stream();
                utils::hide_recording_overlay(&ah);
                set_tray_state(&ah, TrayIconState::Idle);
            }
        });

        debug!(
            "TranscribeAction::stop completed in {:?}",
            stop_time.elapsed()
        );
    }
}

// Cancel Action
struct CancelAction;

impl ShortcutAction for CancelAction {
    fn start(&self, app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        utils::cancel_current_operation(app);
    }

    fn stop(&self, _app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        // Nothing to do on stop for cancel
    }
}

// Test Action
struct TestAction;

impl ShortcutAction for TestAction {
    fn start(&self, app: &AppHandle, binding_id: &str, shortcut_str: &str) {
        log::info!(
            "Shortcut ID '{}': Started - {} (App: {})", // Changed "Pressed" to "Started" for consistency
            binding_id,
            shortcut_str,
            app.package_info().name
        );
    }

    fn stop(&self, app: &AppHandle, binding_id: &str, shortcut_str: &str) {
        log::info!(
            "Shortcut ID '{}': Stopped - {} (App: {})", // Changed "Released" to "Stopped" for consistency
            binding_id,
            shortcut_str,
            app.package_info().name
        );
    }
}

// Static Action Map
pub static ACTION_MAP: Lazy<HashMap<String, Arc<dyn ShortcutAction>>> = Lazy::new(|| {
    let mut map = HashMap::new();
    map.insert(
        "transcribe".to_string(),
        Arc::new(TranscribeAction {
            post_process: false,
        }) as Arc<dyn ShortcutAction>,
    );
    map.insert(
        "transcribe_with_post_process".to_string(),
        Arc::new(TranscribeAction { post_process: true }) as Arc<dyn ShortcutAction>,
    );
    map.insert(
        "cancel".to_string(),
        Arc::new(CancelAction) as Arc<dyn ShortcutAction>,
    );
    map.insert(
        "test".to_string(),
        Arc::new(TestAction) as Arc<dyn ShortcutAction>,
    );
    map
});

#[cfg(test)]
mod tests {
    #[test]
    fn brand_cleanup_guard_keeps_ordinary_words_and_resolved_brands() {
        let entries = vec![
            crate::brand_dictionary::BrandEntry {
                id: "blinkit".into(),
                brand: "Blinkit".into(),
                aliases: vec!["blanket".into()],
                context_words: vec!["groceries".into()],
                exclude_words: vec![],
            },
            crate::brand_dictionary::BrandEntry {
                id: "canva".into(),
                brand: "Canva".into(),
                aliases: vec!["canvas".into()],
                context_words: vec!["instagram".into()],
                exclude_words: vec!["paint".into()],
            },
            crate::brand_dictionary::BrandEntry {
                id: "zomato".into(),
                brand: "Zomato".into(),
                aliases: vec!["tomato".into()],
                context_words: vec!["dinner".into()],
                exclude_words: vec![],
            },
        ];
        let wrong = super::ProcessedTranscription {
            final_text: "Bring Blinkit and paint on Canva.".into(),
            post_processed_text: Some("Bring Blinkit and paint on Canva.".into()),
            post_process_prompt: Some("cleanup".into()),
        };
        let result = super::finish_brand_output(
            wrong,
            "Bring a blanket and paint on canvas",
            true,
            &entries,
        );
        assert_eq!(result.final_text, "Bring a blanket and paint on canvas");
        assert!(result.post_processed_text.is_none());
        let valid = super::ProcessedTranscription {
            final_text: "Order groceries from Blinkit. Bring a blanket.".into(),
            post_processed_text: Some("Order groceries from Blinkit. Bring a blanket.".into()),
            post_process_prompt: None,
        };
        let result = super::finish_brand_output(
            valid,
            "Order groceries from Blinkit and bring a blanket",
            true,
            &entries,
        );
        assert_eq!(
            result.final_text,
            "Order groceries from Blinkit. Bring a blanket."
        );
        assert!(result.post_processed_text.is_some());
        // Explicit retractions that remove a configured brand must still pass.
        let retraction = super::ProcessedTranscription {
            final_text: "Order groceries from Zomato.".into(),
            post_processed_text: Some("Order groceries from Zomato.".into()),
            post_process_prompt: None,
        };
        let result = super::finish_brand_output(
            retraction,
            "Order groceries from Blinkit, sorry, Zomato",
            true,
            &entries,
        );
        assert_eq!(result.final_text, "Order groceries from Zomato.");
        assert!(result.post_processed_text.is_some());
    }
    use super::{
        apply_output_formatting, complete_unless_cancelled, finish_cleanup, is_blank_transcription,
        should_use_streaming_overlay, strip_think_block,
    };
    use crate::settings::OverlayStyle;
    use std::future;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;

    #[test]
    fn email_preparation_protects_spoken_digits_before_profile_cleanup() {
        let mut settings = crate::settings::get_default_settings();
        settings.email_formatting_enabled = true;
        let source = "Send an email to Alex Smith two one one at the example dot com";
        let prepared = super::prepare_transcription(source, &settings);
        assert_eq!(prepared, "Send an email to alexsmith211@example.com");
        let profile = crate::writing_profiles::WritingProfile {
            enabled: true,
            ..Default::default()
        };
        for wrong in [
            "Send an email to alex.smith@twooneone.example.com.",
            "Send an email to alexsmith@example.com.",
        ] {
            let result = super::finish_profile_output(
                super::ProcessedTranscription {
                    final_text: wrong.into(),
                    post_processed_text: Some(wrong.into()),
                    post_process_prompt: None,
                },
                &prepared,
                &profile,
            );
            assert_eq!(result.final_text, prepared);
            assert!(result.post_processed_text.is_none());
        }
        settings.email_formatting_enabled = false;
        assert_eq!(super::prepare_transcription(source, &settings), source);
    }

    #[test]
    fn regular_dictation_uses_the_opted_in_profile_and_can_be_disabled() {
        let mut settings = crate::settings::get_default_settings();
        assert!(!super::should_process_output(&settings, false));
        assert!(super::should_process_output(&settings, true));
        settings.post_process_enabled = true;
        settings.writing_profile.enabled = true;
        assert!(super::should_process_output(&settings, false));
        settings.writing_profile.enabled = false;
        assert!(!super::should_process_output(&settings, false));
        settings.writing_profile.enabled = true;
        settings.post_process_enabled = false;
        assert!(!super::should_process_output(&settings, false));
    }

    #[test]
    fn profiles_preserve_contextual_words_and_exact_fallback() {
        let profile = crate::writing_profiles::WritingProfile {
            enabled: true,
            ..Default::default()
        };
        let original = "I has two books";
        let success = super::ProcessedTranscription {
            final_text: "I have two books.".into(),
            post_processed_text: Some("I have two books.".into()),
            post_process_prompt: None,
        };
        let result = super::finish_profile_output(success, original, &profile);
        assert_eq!(result.final_text, "I have two books.");
        assert!(result
            .post_process_prompt
            .unwrap()
            .contains("Writing mode: Grammar only"));
        let failure = super::ProcessedTranscription {
            final_text: "2 books".into(),
            post_processed_text: None,
            post_process_prompt: None,
        };
        assert_eq!(
            super::finish_profile_output(failure, original, &profile).final_text,
            original
        );
        let changed = super::ProcessedTranscription {
            final_text: "I approve".into(),
            post_processed_text: Some("I approve".into()),
            post_process_prompt: None,
        };
        let result = super::finish_profile_output(changed, "I do not approve", &profile);
        assert_eq!(result.final_text, "I do not approve");
        assert!(result.post_processed_text.is_none());
    }

    #[test]
    fn blank_transcription_is_detected() {
        assert!(is_blank_transcription(""));
        assert!(is_blank_transcription("   "));
        assert!(is_blank_transcription("\t\n  \r\n"));
    }

    #[test]
    fn non_blank_transcription_is_kept() {
        assert!(!is_blank_transcription("hello"));
        assert!(!is_blank_transcription("  hello  "));
    }

    #[test]
    fn unusable_cleanup_keeps_the_exact_original_for_paste() {
        tauri::async_runtime::block_on(async {
            let original = "Um, ship version 2.5.";
            let timeout = Duration::from_millis(20);
            for response in [None, Some(" \n\t".to_string())] {
                let result = finish_cleanup(original, future::ready(response), timeout).await;
                assert_eq!(result.final_text, original);
                assert!(result.post_processed_text.is_none());
            }

            let result = finish_cleanup(original, future::pending(), timeout).await;
            assert_eq!(result.final_text, original);
            assert!(result.post_processed_text.is_none());

            let cleaned = "Ship version 2.5.";
            let result =
                finish_cleanup(original, future::ready(Some(cleaned.to_string())), timeout).await;
            assert_eq!(result.final_text, cleaned);
            assert_eq!(result.post_processed_text.as_deref(), Some(cleaned));
        });
    }

    #[test]
    fn number_formatting_follows_cleanup_success_and_fallback() {
        tauri::async_runtime::block_on(async {
            for response in [
                None,
                Some(" \n".to_string()),
                Some("Buy twenty five chairs.".to_string()),
            ] {
                let result = finish_cleanup(
                    "Buy twenty five chairs.",
                    future::ready(response),
                    Duration::from_millis(20),
                )
                .await;
                let result = apply_output_formatting(result, true, false);
                assert_eq!(result.final_text, "Buy 25 chairs.");
                if let Some(cleaned) = result.post_processed_text {
                    assert_eq!(cleaned, result.final_text);
                }
            }
        });
    }

    #[test]
    fn email_formatting_follows_cleanup_success_and_fallback() {
        tauri::async_runtime::block_on(async {
            for response in [
                None,
                Some("My email is john at the rate gmail dot com.".to_string()),
            ] {
                let result = finish_cleanup(
                    "My email is john at the rate gmail dot com.",
                    future::ready(response),
                    Duration::from_millis(20),
                )
                .await;
                let result = apply_output_formatting(result, true, true);
                assert_eq!(result.final_text, "My email is john@gmail.com.");
                if let Some(cleaned) = result.post_processed_text {
                    assert_eq!(cleaned, result.final_text);
                }
            }
        });
    }

    #[test]
    fn completed_operation_returns_its_output() {
        let result = tauri::async_runtime::block_on(complete_unless_cancelled(
            future::ready("done"),
            || false,
        ));

        assert_eq!(result, Some("done"));
    }

    #[test]
    fn pending_operation_stops_after_cancellation() {
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancelled_for_thread = Arc::clone(&cancelled);
        let cancel_thread = thread::spawn(move || {
            thread::sleep(Duration::from_millis(10));
            cancelled_for_thread.store(true, Ordering::Release);
        });

        let result = tauri::async_runtime::block_on(complete_unless_cancelled(
            future::pending::<()>(),
            || cancelled.load(Ordering::Acquire),
        ));

        cancel_thread.join().unwrap();
        assert_eq!(result, None);
    }

    #[test]
    fn leading_think_block_is_stripped() {
        assert_eq!(
            strip_think_block("<think>pondering...</think>Cleaned text."),
            "Cleaned text."
        );
        assert_eq!(
            strip_think_block("  \n<think>multi\nline</think>\n  Cleaned text."),
            "Cleaned text."
        );
    }

    #[test]
    fn content_without_think_block_is_unchanged() {
        assert_eq!(strip_think_block("Cleaned text."), "Cleaned text.");
        assert_eq!(
            strip_think_block("Mentions <think> mid-sentence."),
            "Mentions <think> mid-sentence."
        );
        // Unclosed block: leave untouched rather than guess
        assert_eq!(
            strip_think_block("<think>never closed"),
            "<think>never closed"
        );
    }

    #[test]
    fn live_overlay_uses_streaming_states_only_for_streaming_models() {
        assert!(should_use_streaming_overlay(OverlayStyle::Live, true));
        assert!(!should_use_streaming_overlay(OverlayStyle::Live, false));
        assert!(!should_use_streaming_overlay(OverlayStyle::Minimal, true));
        assert!(!should_use_streaming_overlay(OverlayStyle::None, true));
    }
}
