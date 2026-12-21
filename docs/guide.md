# Playing and building Respec: Forever

## Play on an AYN Odin or Thor

### Install the WoW compatibility runtime

Open Steam once to set up its folders. Start the Respec AppImage and choose **Install Armada Proton** when prompted. Respec downloads the [official ARM64 release](https://github.com/armada-os/armada-proton/releases/latest), verifies its SHA-256 checksum and installs it in Steam’s `compatibilitytools.d/armada-proton` folder. Setup resumes automatically. The installer uses Python 3.10 or later and needs no administrator access.

Choose **Cancel** to stop the download or **Try again** after a failure. Respec removes temporary files and leaves existing installations alone.

Armada Store recognizes the installed folder. Its current update checker requires a Store-managed version record, so it won’t offer updates for this installation. Respec leaves the Store’s records alone.

If another compatible Proton is available, **Continue with existing Proton** skips the recommendation for this launch. To keep using a different build, choose it under **Settings → Proton version**. Respec respects a saved selection or a `DSF_PROTON` override.

To use the patched WoW compatibility build, switch to Desktop Mode and open Steam. In the Steam library, enable the **Tools** filter. Install **Steam Linux Runtime 4 (ARM64)** and **Proton Experimental (ARM64)** in Steam's default library.

Download and read the installer in a terminal.

```sh
curl -fL --proto '=https' -o install-wow-proton.sh \
    https://raw.githubusercontent.com/JPyke3/DS-Forever-armada/main/armada/install-wow-proton.sh &&
    less install-wow-proton.sh
```

After reviewing the script, run it as your desktop user.

```sh
bash install-wow-proton.sh
```

The script verifies the pinned Proton archive and copies the ARM64 graphics DLLs from your Steam installation. This setup reached character creation on a single-screen Odin 3 Portal with its system Vulkan driver. [Proton compatibility build](https://github.com/aanze/wow-arm64-armada/releases/tag/proton-11.0-2e-arm64-fix-1)

Select **proton-11.0-2e-arm64-fix** in **Proton version** to use this build. If the script reports an incompatible existing tool, move the directory it prints out of Steam’s `compatibilitytools.d` and run the script again. The Thor sign-in test also used a separate Vulkan driver. [Thor Turnip setup](ui-parity.md#current-thor-checkpoint)

### Open the AppImage

If you already use DS Forever Armada, keep the AppImage at the same path so your Steam shortcut still works. Respec reuses the game folder, Proton prefix, settings, and saved login. There is no need to move your files.

1. Download `Respec-Forever-aarch64.AppImage` from [Releases](https://github.com/JPyke3/DS-Forever-armada/releases).
2. Make the AppImage executable in your file manager or run `chmod +x Respec-Forever-*.AppImage`. Open it.
3. On first launch, select **US**, **EU**, **Korea**, or **Taiwan**. Choose **Install directly**, or choose the folder containing `.build.info`, `Data/`, and `_forever_/Wow-arm64.exe`.
4. When the checks finish, **Game → Play** has focus. Press the button shown for **Select** to play or use the D-pad to configure this client first.

### Before you play

Press **Left** or **Right** to switch between **Game**, **Add-ons**, **Battle.net** and **Settings**. The row wraps, so one press left from Game opens Settings. Press **Up** or **Down** to move through commands and the button shown for **Select** to open one. The selected category slides between the two arrows. The gold pointer stays below the active icon as the list scrolls. Look to the right of a row for an add-on’s status or a saved setting. You can also tap a category or command.

Press the button shown for **Back** or tap the prompt at the bottom to return one level. From another category, **Back** returns to **Game → Play**. Category switching pauses while a form, detail screen or install is open.

To quit without starting WoW, select **Game → Exit launcher**. From **Play**, press **Up** once to reach it. Pressing **Back** on the Game menu keeps the launcher open. **Exit launcher** is also available during first-time setup and on game startup errors.

Use **Game → Choose folder** to switch clients. **Update** appears here for managed installations. **Settings** contains graphics, Proton version, game region and Respec enhancements. For WoW Forever, it also includes **Auto-update add-ons**. Open a setting to see its choices. **Current** marks the saved choice. Follow the button hints at the bottom to confirm or go back without saving.

The launcher fetches the WoW Forever background and icons from Blizzard. The WoW Forever crest marks **Game**. The spellbook opens **Add-ons** and the gear opens **Settings**. When you open a detail, its category stays lit and the arrows disappear until you return. Cached artwork works offline. If a download fails, the launcher shows a small gold-rimmed symbol in place of each missing icon. If the background is missing, the launcher looks for a painting in the local game files.

During updates and startup, **Game** stays highlighted. A moving gold light means the launcher is waiting for the next status report. A percentage appears when the current step reports its progress.

**Add-ons** opens the manager for the selected client. On WoW Forever, select a package to check its size and status, install or repair it, or change its options. Spoken has two speech controls and optional audio packs. Highlight a pack to see its version and download size or installation status below the list. Respec applies the speech controls at launch. To add your own packages, choose **Import ZIPs…**, select trusted archives in the system file picker, review the folders and confirm. The picker may need touch. Removal moves Respec-owned folders to a backup and leaves account and character data in place. **B** cancels a removal or returns to the previous selection. In the companion, **Settings → General → Polestar companion** only changes visibility.

To turn off updates for all catalog add-ons and Spoken audio packs, open **Settings → Auto-update add-ons** and select **Off**. Respec skips the update check when you press **Play**. You can still see available versions in **Add-ons**.

Automatic updates are on by default, even when Respec enhancements are off. If you turned off updates for any add-on in an earlier build, the global switch starts at **Off**. Turn it on to update all eligible add-ons.

When you press **Play** with automatic updates on, Respec checks GitHub for stable releases of Polestar, Spoken, its installed audio packs, Manners, Loot Sparkles, Smart Graphics, and LevelSmith. QuestTrail updates when Respec ships a newer catalog version.

Respec downloads smaller updates first. All automatic downloads share a two-minute window on each launch. Some audio packs exceed 1 GB. If a download times out, Respec keeps your copy and tries again the next time you play. Respec leaves manual installs, imported ZIPs, and incomplete packages alone.

Respec checks each download’s size, SHA-256 checksum, and add-on folders before it replaces your copy. It keeps the previous version in a hidden backup folder under `Interface/AddOns`. If the check or download fails, you can still play with your installed version.

**Battle.net** offers three choices for WoW Forever.

- **Sign in with Battle.net** selects experimental browser sign-in. Press **Play** to open Blizzard’s website in a private WebKit window. Check the displayed site before entering details. Use touch or the Steam keyboard for account entry and verification. Respec requests a fresh session using the Wine helper. This option does not save your password or remove an existing wallet login. The choice lasts for this launcher session. Close the window to cancel. If sign-in fails, choose **Battle.net → Use game sign-in**.
- **Use game sign-in** leaves sign-in to WoW.
- **Email and password** lets you choose **Use once** or **Save login**. A saved login uses the system wallet for this client. To remove one, choose **Forget saved login** twice.

If KDE Wallet has no wallet yet, **Save login** keeps both fields and highlights **Use once**. Select it and press **Play** to sign in for this launch using a temporary `login.txt`.

To save the login instead, switch to Desktop Mode and open the AppImage directly outside Steam. Choose **Battle.net → Email and password**, enter your details and select **Save login**. Choose **Set up and save** and complete the KDE Wallet wizard. The wallet password protects your wallet. Respec reuses the saved login for this client on later launches.

Browser sign-in requires the packaged helper, a WoW Forever build number in `.build.info`, and host Python 3 with PyGObject, GTK 4 and WebKitGTK 6.0. The browser starts a new private session each time. Third-party challenges and authenticator flows may fail. The bridge stores a Windows-protected game credential in the Proton prefix during play and removes it on normal exit. A forced shutdown can leave that protected entry behind.

On a normal launch, tagged AppImages check GitHub Releases for a newer Respec version, including previews. Respec compares SemVer precedence, so `preview.10` follows `preview.9`. Older releases and changes to build metadata alone never prompt an update.

Choose **Update and restart** to verify the download against GitHub’s SHA-256 digest and replace the AppImage at the same path. If the new launcher fails to display its window and confirm the expected version within 45 seconds, Respec restores the previous AppImage. Choose **Skip for this launch** to continue to the WoW checks. Those checks also continue when GitHub is unavailable.

If you use DS Forever Armada Preview 5 or earlier, install a release that includes the updater manually once. Source builds, untagged AppImages, and explicit launcher options such as `--choose` or `--update` proceed directly to their usual action.

**Mainland China (CN)** requires [NetEase sign-in in a browser](https://github.com/Jreese702/DS-Forever/blob/6439cef143ae0cc16a878c770fd930689c998a46/companion/app/src/main/java/com/jrees/wowcompanion/GameRegion.kt#L94-L99). WoW’s in-game password screen cannot complete that step. Respec can read CN patch tables, but it cannot launch a mainland China session. A saved CN region, a CN build, or an inherited CN portal stops setup. If you also play in a supported region, select it and confirm its game folder.

A saved or one-use login uses a private, temporary `login.txt` beside the selected client. Save credentials only for a client you trust.

### Respec enhancements

On an Odin or another single-screen device, **Play** starts WoW without the companion or its bundled add-ons. This applies even if an earlier release saved enhancements as **On**. To try them, open **Settings → Experimental → Respec enhancements → On**. Choose **Off** in the same menu to switch back.

With two displays, enhancements stay on by default. Use **Settings → Respec enhancements** to change that choice. Respec remembers the two choices separately.

**Polestar and other third-party add-ons work with enhancements off.** Choose **Add-ons → Polestar → Install** to use the quest guide on its own. You can also choose Polestar or Smart Graphics during setup.

On **Play**, Respec moves only its bundled companion add-ons to `Interface/.dsf-disabled-addons` when enhancements are off. If an earlier version moved third-party packages there, play once to restore them. You can leave enhancements off. Respec keeps your saved variables and any add-ons you installed yourself.

Turning enhancements on restores the bundled add-ons and enables their game log. Respec also downloads QuestieDB for the companion if it’s missing. An installed copy stays available when you turn enhancements off.

### Game files and logs

If FUSE cannot mount the AppImage, run `APPIMAGE_EXTRACT_AND_RUN=1 ./Respec-Forever-aarch64.AppImage`. The default download and Wine prefix are under `~/.local/share/ds-forever-armada/`. Proton output goes to `~/.local/state/ds-forever-armada/session.log`.

Set `DSF_RECLAIM_LOG_PADDING=1` when starting the launcher to free disk blocks used by consumed add-on padding in `Logs/General.log`. This opt-in applies to the companion started by the launcher for a Respec-managed WoW Forever installation. The log keeps its logical size and the latest 8 MiB. Reclaimed padding reads back as zero bytes. Keep the option off if you rotate or edit the log while playing. Linux cannot make the identity and content checks atomic with hole punching. Reclamation stops if the log changes identity or the filesystem refuses the operation.

Game data and `WTF/` settings stay outside the AppImage.

To add in-game graphics tuning, open **Add-ons → Smart Graphics → Install**. Open `/fsg` in WoW to choose a target FPS and enable Smart mode. The launcher keeps any existing copy of the add-on. While Smart mode is on, the launcher’s frame limit steps aside for the next start and the saved choice stays. It applies again when Smart mode is off. Low-memory graphics still apply. The [fork catalogue](forever-forks.md) and [optimization review](fork-optimizations.md) record the upstream performance work.

### Choose a Proton version

Open **Settings → Proton version**. **Automatic (Armada default)** first looks for an executable `compatibilitytools.d/armada-proton/proton` in your Steam directory. Armada Proton can run without **Steam Linux Runtime 4 (ARM64)**. If Armada Proton is unavailable, Automatic tries the system ARM64 Proton. With **Steam Linux Runtime 4 (ARM64)** installed, Automatic then tries other Steam ARM64 builds, starting with the patched compatibility build when available.

Confirm a build to save it for future launches. If the saved version becomes unavailable, select **Proton version** on the error screen to choose an installed build or return to **Automatic (Armada default)**. On the error screen, select **Try again**.

For a launch-specific override, set `DSF_PROTON=/path/to/arm64-proton` to a directory containing an executable `proton`. The override takes precedence over the saved choice.

## Play from Steam Gaming Mode

1. In Desktop Mode on Armada, move the executable AppImage to a permanent folder such as `~/Applications`. You can choose or install WoW on your first Gaming Mode launch.
2. In Steam, choose **Games → Add a Non-Steam Game to My Library → Browse** and select the AppImage. Name the shortcut **Respec: Forever**. Under **Compatibility**, leave **Force the use of a specific Steam Play compatibility tool** unchecked. The AppImage starts ARM64 Proton for WoW.
3. Switch to Gaming Mode and launch **Respec: Forever** from your library. Under the shortcut’s **Controller** settings, enable Steam Input and start with the **Gamepad** layout. Add a **Show Virtual Keyboard** binding to type through the Steam overlay. [Steam Input bindings](https://partner.steamgames.com/doc/features/steam_controller/legacy_mode)

In Thor Gaming Mode, use the upper display for setup, Battle.net sign-in and launch progress. Use Steam’s virtual keyboard to type before entering the world. With Respec enhancements enabled, the lower display shows a dim Respec logo until a character enters the world. The dashboard replaces the logo automatically. Logging out restores the logo. Exiting the launcher returns the lower display to Armada.

If you enable experimental enhancements on a single Steam display with X11 or XWayland, the companion appears over the game when you enter the world. Tap **Chat**, **Quests**, the map or **Bags** to open a room. In Chat, **Type** opens the companion keyboard. On the map, **Y** switches between the compact view and the larger map with buffs, debuffs and mail. Press **B** to close a detail or return to the game. Hold a party row to set focus. Outside Steam, the optional single-screen companion runs in a window.

With standard controls in Desktop Mode or Gaming Mode, press **Start** while WoW has focus and you're out of combat to open the companion's ring. Aim at a room and let the stick return to center. Use the bumpers to change ring pages and the D-pad for the four shortcuts below the ring. To confirm with a button, choose the button under **Settings → Controller → Pause menu → Pick**.

With standard controls on two screens, tap **Browse** on Home or press **Select** to return to the last main room. The shortcut uses the default UI-focus key when it's available. Party mode and pending invitations keep priority. Tap the room title or press **Start** to reopen the ring. Combat returns the controller to WoW.

- **Bumpers** follow the room names in the header. In Polestar, the header also shows neighboring action groups.
- **Triggers** or a horizontal swipe turn pages in Bags, Spellbook and Friends. Use the D-pad within the grid. Press the filter button twice to switch between Overview and Details.
- **Settings → Bottom screen** controls idle wing layout, wing size and the Home target. **Settings → General → Motion** reduces room transitions.

The prompts between the spell wings follow the same physical button layout as the wings. With the standard Steam Input mapping, use these buttons.

| Action | Nintendo | Xbox |
| --- | --- | --- |
| Inspect or select | B | A |
| Back or Home | A | B |
| Item options, Bind, social actions or Polestar steps | Y | X |
| Filter or Polestar actions | X | Y |

Home shows player health and power above the map. A selected target appears on the right. A tilde (`~`) marks a player estimate. A striped bar with `?` means WoW has withheld the current value.

Open **Chat** or **Bags** from the Start ring. Home also offers a Chat shortcut when the target panel is empty. Drafts stay with their destinations. On **All**, use **Send to** to choose a destination. Check the recipient before pressing **Send**. Standalone mode offers **Copy draft**. Whispers opened from a player menu stay copy-only until you explicitly choose a destination.

When you press **Send**, the add-on writes the message text and destination to the local game log (`Logs/General.log`) so Respec can check them before delivery. The record can remain even if sending fails. Review the log before sharing it.

### Speech typing

Before you play, open **Add-ons → Respec Voice → Spoken language**. Choose the language you’ll speak. This leaves the launcher and WoW languages alone. If you need a model, review the download and choose **Download and enable (60 MB)**. Respec verifies the file before switching. Choose **Off** to keep the model for later.

English uses Whisper base.en. Spanish, French, German, Italian, Portuguese, Russian, Korean and Chinese share one multilingual Whisper base download. Once a model is installed, you can switch between its languages offline. The AppImage includes the recognizer. Your system needs PipeWire’s `pw-record`.

**During play**, hold the left bumper, then hold the left face button for about half a second. That's **L1 + Y** on Thor's Nintendo layout or **LB + X** on Odin's Xbox layout. A microphone marks the shortcut on the bumper's targeting wing when the slot is free. Speak when **Listening** appears. Release both buttons to open WoW chat with an unsent draft.

Wait for the transcript to finish and check the text and destination. Use WoW's **Send** or **Back** button. Back keeps the draft. The button hints follow the chat window and hide if there is no room around it.

**For a command**, start with “slash” and say the command and its arguments. “Slash wave” drafts `/wave`. “Slash invite Aurora” drafts `/invite Aurora`. You can use WoW and add-on commands. Speak the command name your game accepts and check any names or targets before pressing **Send**. Releasing the button never runs the command. In companion Chat, copy a command into WoW to use it.

To remap the shortcut, open **Options → AddOns → Respec Voice**. Under **Hold to talk**, move up or down with the D-pad and press **A** to select one choice. Pair **LB** or **RB** with **X**, **Y**, or **B**, or choose **X** alone or **Off**. The default is **LB + X**. WoW also receives the presses, so an assigned targeting action can still fire. A custom **Respec Voice → Hold to Talk** assignment in **Key Bindings** takes precedence over the selected preset.

Respec Voice uses WoW's default `/` binding to open chat. If you changed that binding, open chat yourself and hold the on-screen microphone. The microphone requires a focused WoW chat box. With chat open, WoW can use the bumpers to switch chat tabs. Right-drag to move it, or hide it in **Options → AddOns → Respec Voice**. Respec Voice works with enhancements on or off.

**In companion Chat**, choose a destination beside the microphone. Hold the same shortcut as in gameplay, hold the microphone on screen or hold **F5** with the companion focused. Release to review. Choose **Edit** to correct the text, then **Send** or **Copy draft**. Use **Type** for the keyboard or **Quick chat** for saved phrases.

The add-on lists Xbox button names. The microphone in companion Chat shows the matching button icons for your layout. If you change the preset in WoW, the icons change with it. With the shortcut off or a custom key the companion can't use, you can still hold the microphone or **F5**.

Live captions appear over WoW as you speak, including when you start from gameplay. In companion Chat they appear in the draft area. Words can change as Whisper hears more. Release to get an editable draft. Check names before you send it. Closing WoW chat cancels dictation. In companion Chat, **Back**, **Escape** or **Cancel** discards the recording or restores the previous draft.

Audio stays on your device. Respec removes temporary recordings and transcripts after use. On compatible Snapdragon handhelds the Hexagon build tries the NPU and retries on the CPU if it fails. To use a local multilingual model, set `DSF_WHISPER_MODEL` to its absolute path. A custom model uses automatic detection until you pick a spoken language. Choose a language the model supports.

### Steam shortcut settings

Use Steam’s **Performance Overlay Level** to show MangoHud. For the operating system’s per-game tweaks, including Auto HDR, set the shortcut’s **Launch Options** to `/usr/libexec/armada/armada-game-launch %command%` and choose the HDR mode in Armada Control.

When you update the AppImage manually, replace it at the same path to keep your Steam shortcut and controller layout. You can use [Tide](../armada/io.github.JPyke3.Respec.png) as the shortcut icon.

If Steam can’t mount the AppImage, use this setting for the shortcut’s **Launch Options**.

```sh
APPIMAGE_EXTRACT_AND_RUN=1 %command%
```

To open setup directly from Steam, use `%command% --choose`. Put any ARM64 Proton or graphics environment variables before `%command%`. This AppImage requires AArch64 Armada Linux. [Tested compatibility stack](ui-parity.md#current-thor-checkpoint)

### Controller focus on Thor

Dual-screen Gaming Mode enables experimental controller focus when you use the companion. Use one Steam Input gamepad with the **Gamepad** layout. Respec reserves **Start** and **Select** for the whole session.

Once you enter the world, press **Start** for the ring or **Select** for the last room, even in combat. A blue halo surrounds the lower screen and an arrow points down from the darkened edge of the upper screen. Click the left stick on the ring for power options.

Press **Select** again to return control to WoW. Opening live bag actions also returns control to WoW. Release held buttons and center the sticks before using them again.

Rumble is unavailable in this mode. If Steam disconnects the virtual pad, relaunch the game to reconnect it. To restore standard controls, set the shortcut’s **Launch Options** to `DSF_CONTROLLER_FOCUS=0 %command%`. If you already have launch options, prefix them with `DSF_CONTROLLER_FOCUS=0`.

## Build the AppImage

On a Thor with Podman, follow the [reusable container instructions](thor-build.md). For a native build, run the commands below from the repository root.

In Gaming Mode on Thor, the lower-screen logo window and companion use tiny-skia software rendering on the dedicated Gamescope socket. This avoids a Vulkan startup stall that can leave the lower screen blank. The upper launcher and WoW keep their usual rendering settings.

On desktop and single-display setups, Iced prefers wgpu and falls back to tiny-skia if wgpu cannot initialize. On a Wayland desktop, the compositor chooses the companion's fullscreen output.

To see which GPU and backend Iced selects, launch with `RUST_LOG=iced_wgpu::window::compositor=info`. Use `ICED_BACKEND=tiny-skia` to run the UI with software rendering.

Build on AArch64 Linux with Rust 1.95 or later, Bash, curl, Git, Python 3, a C++ compiler, GNU coreutils, and squashfs-tools 4.6 or later. The launcher uses `if let` guards, which Rust stabilized in 1.95. Install the GLib, GdkPixbuf, fontconfig, xkbcommon, and zlib development files, plus LLVM's `clang`, `llvm-dlltool`, and `lld-link`.

```sh
cargo test --locked --manifest-path armada/Cargo.toml
cargo build --locked --release --manifest-path armada/Cargo.toml
armada/build-casc.sh dist/respec-casc-read
bash armada/touch/build-post.sh "$PWD/dist/post.exe"
armada/battlenet/build.sh dist/wow-session-bridge.exe
APPIMAGE_SESSION_HELPER=dist/wow-session-bridge.exe \
APPIMAGE_CASC_HELPER=dist/respec-casc-read APPIMAGE_TOUCH_HELPER=dist/post.exe \
    armada/build.sh dist/Respec-Forever-aarch64.AppImage
```

`armada/build.sh` packages the release binary from `armada/target/release/`. Set `APPIMAGE_RUST_BINARY` if you built it elsewhere. The script fetches the pinned AppImage runtime and checks its digest. Run `armada/build-appimage.sh --help` for offline inputs.

Set `APPIMAGE_RELEASE_TAG` to the GitHub release tag when building a release locally. The AppImage workflow sets this from the Git tag. The packaged launcher reports that version with `--version` and uses it to compare releases.

The AppImage needs Wayland or X11, GLib, GdkPixbuf, and curl at runtime. For game launch it also needs ARM64 Proton. Saving a login requires libsecret and a Secret Service wallet such as KDE Wallet. Use a disposable profile for [fixture verification](../.agents/skills/verify-armada/SKILL.md).

### Release compatibility

Publish both AppImages from the tagged workflow artifact. The one named `DS-Forever-Armada-aarch64.AppImage` is an identical copy for older updaters. Respec looks for `Respec-Forever-aarch64.AppImage`. Keep the existing repository URL in the updater while it hosts releases.

The `ds-forever-armada` directories, `DSF_*` launch options, and wallet schema still identify existing installations. The bundled add-ons retain the original author and saved variable names.

### Updating the icon

Edit [Tide](../armada/art/respec.svg), then export the desktop and add-on icons from the repository root with ImageMagick and librsvg.

```sh
magick -background none -density 384 RSVG:armada/art/respec.svg -resize 512x512 -strip PNG32:armada/io.github.JPyke3.Respec.png
magick armada/io.github.JPyke3.Respec.png -resize 64x64 -depth 8 -type TrueColorAlpha -strip -compress none armada/assets/addons/WowCompanion/Media/respec.tga
(cd armada/assets/addons && md5sum WowCompanion/Media/respec.tga)
```

Replace the matching line in [the add-on manifest](../armada/assets/manifest.txt) with the checksum output.
