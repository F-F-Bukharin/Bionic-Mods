# Saved model settings (models deleted 2026-12-19 to make room for Basalt packs)

The model files were deleted. Everything needed to bring them back exactly as tuned is here.
To restore: download the files below into `C:\Users\Huntress\.lmstudio\models\<repo path>\`, close Bionic,
copy the folder's `model.yaml` + `manifest.json` back to `hub\models\local\<name>\`, and (Qwen only) re-apply
the patched chat template (see below). `model-data.json.2026-12-19` is a copy of `.internal\model-data.json`
(pins, per-model engine overrides) from the day of deletion.

## Qwen 4 Optimal (llama.cpp) — `local/qwen-4-optimal`
- Repo: https://huggingface.co/SC117/Qwen4-35B-A3B-abliterated-GSQ-RCO-GGUF
- Files (into `models\SC117\Qwen4-35B-A3B-abliterated-GSQ-RCO-GGUF\`):
  - `Qwen4-35B-A3B-GSQ-RCO-IQ3_XXS-abliterated-00001-of-00002.gguf` 15,537,914,144 bytes, sha256 `8c10000e08a4c97def0fdddf0aeda3bb9c801c832eb256d56aee03c0b5e4b4f3` (stock; ours had a patched template, below)
  - `Qwen4-35B-A3B-GSQ-RCO-IQ3_XXS-abliterated-00002-of-00002.gguf` 11,520,258,240 bytes
  - `mmproj-BF16.gguf` 902,822,144 bytes (vision projector; Bionic's image subagent used this model)
- Settings: `qwen-4-optimal-llama\model.yaml` (load flags, sampling, the user's exact system prompt —
  canonical copy also in `atlas\prompts\qwen-4-optimal-system-prompt.md`; never edit it without the user's OK).
- Chat template: the local shard 1 had a patched `tokenizer.chat_template`:
  `chat-template.patched.jinja` (11,670 chars, sha256 6714d4c3…), original in `chat-template.original.jinja`.
  Re-apply with LM Studio's per-model prompt-template override, or patch the GGUF the same way.
- Replaced by: Basalt "Qwen 4 Optimal-B" (External API, gate :8080), 1,163 tok/s at 20 slots.
- Note: `apps\bionic\.internal\settings.json` `visionSubagentModelSpecifier` still points at
  `local/qwen-4-optimal`; image reading through Bionic's vision subagent is broken until it points at a model with vision.

## Gpt4chan Meme — `local/gpt4chan-meme` (also listed as "GPT4chan 24B I1")
- Repo: https://huggingface.co/mradermacher/GPT4chan-24B-i1-GGUF
- File (into `models\mradermacher\GPT4chan-24B-i1-GGUF\`): `GPT4chan-24B.i1-IQ4_XS.gguf` 12,758,928,768 bytes,
  sha256 `9ab0bc791a1261cc436ca9f8a66bea82632da0f16f8532856c6e0286633bd0e4`
- Settings: `gpt4chan-meme\model.yaml` (unpinned, 32k, system prompt exactly
  "Act like 4chan, behave like whatever the mood fits").
