# ZENO plugins

A plugin adds spoken commands to ZENO. It is a folder containing one `plugin.json`, placed in ZENO's plugins folder (Permissions › Plugins › **Open plugins folder**; by default `%LOCALAPPDATA%\ai.zeno.desktop\plugins`).

Plugins contain **no code**. Each command is a list of steps written in ZENO's own command language (the same sentences you could say). When ZENO loads a plugin it parses every step with its deterministic parser; a step it doesn't understand makes the plugin unhealthy, and an unhealthy plugin never runs.

## Example

`examples/plugins/focus-time/plugin.json`:

```json
{
  "id": "focus-time",
  "name": "Focus time",
  "version": "1.0.0",
  "zeno": ">=0.3.0 <0.5.0",
  "description": "Quiet sound, open Notepad beside the window you're in, and a break reminder.",
  "permissions": ["app:notepad", "connector:audio"],
  "commands": [
    {
      "phrases": ["start focus time", "focus time start pannu", "focus mode on"],
      "steps": ["set the volume to 20", "open notepad beside it", "remind me in 25 minutes to take a break"]
    }
  ]
}
```

## Fields

| Field | Rules |
|---|---|
| `id` | 1–48 characters: `a–z`, `0–9`, `-`, `_`. Unique. |
| `name`, `description`, `author` | Shown in Permissions. |
| `version` | Semantic version of the plugin. |
| `zeno` | ZENO versions it supports: `>=0.3.0 <0.5.0`, `^0.3`, `0.3.x` or `*`. Outside the range the plugin is not loaded. |
| `permissions` | What its steps need, as `app:<id>`, `connector:<name>`, `folder:<name>`, `site:<host>`. Shown with ✓ when you have allowed it. **Declaring a permission grants nothing**: a step without your grant is refused like any request. |
| `commands` | 1–32 commands. Each has 1–10 `phrases` (3–80 characters, any language) and 1–10 `steps`. |

Unknown fields (for example `script`) make the manifest invalid.

## Safety rules (enforced)

* **Off until enabled.** A new plugin is listed but does nothing until you switch it on.
* **Same checks as you.** A plugin command runs as one ordinary task: your grants, trusted reviews for anything consequential (moving or deleting files, settings, power, sending), evidence, *Stop everything* and undo all apply.
* **No shadowing.** A phrase ZENO already understands (for example "open calculator") or a stop word ("stop", "quiet", "undo") is ignored with a warning; ZENO's own command wins.
* **No nesting.** Steps can't run, save or schedule routines or other plugins.
* **Limits.** Manifest ≤ 64 KB, ≤ 32 commands, ≤ 10 steps each.
* **Health.** Permissions › Plugins shows load errors, warnings, and each plugin's last run and result.
