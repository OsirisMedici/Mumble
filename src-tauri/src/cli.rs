use clap::Parser;
use std::path::PathBuf;

#[derive(Parser, Debug, Clone, Default)]
#[command(name = "karen-voice", about = "Mumble - Speech to Text")]
pub struct CliArgs {
    /// Export the native API bindings to this path and exit without opening UI.
    #[arg(long, value_name = "PATH")]
    pub export_bindings: Option<PathBuf>,

    /// Start with the main window hidden
    #[arg(long)]
    pub start_hidden: bool,

    /// Open text-only profile settings without recording or keyboard shortcuts.
    #[arg(long)]
    pub profile_settings: bool,

    /// Preview saved writing-profile settings against text, without mic or paste.
    #[arg(long, value_name = "TEXT")]
    pub preview_writing_profile: Option<String>,
    /// Preview the regular dictation output path, including an enabled profile.
    #[arg(long, value_name = "TEXT")]
    pub preview_dictation: Option<String>,
    /// Exercise cleanup with an 8-second draft lead, without mic/paste/history.
    #[arg(long, value_name = "TEXT")]
    pub preview_live_cleanup: Option<String>,
    /// Apply the saved brand dictionary to text without recording or a model.
    #[arg(long, value_name = "TEXT")]
    pub preview_brand_dictionary: Option<String>,

    /// Disable the system tray icon
    #[arg(long)]
    pub no_tray: bool,

    /// Toggle transcription on/off (sent to running instance)
    #[arg(long)]
    pub toggle_transcription: bool,

    /// Toggle transcription with post-processing on/off (sent to running instance)
    #[arg(long)]
    pub toggle_post_process: bool,

    /// Cancel the current operation (sent to running instance)
    #[arg(long)]
    pub cancel: bool,

    /// Enable debug mode with verbose logging
    #[arg(long)]
    pub debug: bool,

    /// Transcribe this WAV (16 kHz mono) headlessly and exit. Runs the same
    /// batch transcription path as the app — no mic, no VAD, no download
    /// (the model must already be installed).
    #[arg(short = 'f', long, value_name = "WAV")]
    pub transcribe_file: Option<PathBuf>,

    /// Model id to load for --transcribe-file (default: the selected model).
    #[arg(long)]
    pub model: Option<String>,

    /// Hard-select the compute device for --transcribe-file by its registry
    /// index (see --list-devices). Omit to use the persisted accelerator
    /// setting. transcribe-cpp (whisper-family) models only.
    #[arg(long, value_name = "N")]
    pub device_index: Option<usize>,

    /// List the transcribe-cpp compute devices (with indices) and exit.
    #[arg(long)]
    pub list_devices: bool,

    /// List the available models (with ids) and exit. Pass an id to --model.
    /// Honors --json for machine-readable output.
    #[arg(long)]
    pub list_models: bool,

    /// Repeat the transcription N times (best_ms reports the fastest run).
    #[arg(long, value_name = "N")]
    pub repeat: Option<usize>,

    /// Emit --transcribe-file results as JSON.
    #[arg(long)]
    pub json: bool,
}
