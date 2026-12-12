<p align="center"><img src="assets/thumbnail.png" width="480" alt="x#of5minuteclips"></p>

# 5-Minute-Splitter

Drag a video in. Get clips of at most 5 minutes out.

- A 10 minute video becomes 2 clips.
- A 12 minute video becomes 3 clips (5 + 5 + 2).
- A 450 minute video becomes 90 clips.

The clips go in a folder next to the original, named `<video name>_clips`. The folder opens when the split is done. The original file is not changed.

It is fast. The video is copied, not re-encoded, so a long video takes seconds and the quality stays the same.

I made this for my own use. It does one thing.

## Download (Windows)

1. Get `xof5minuteclips-windows.zip` from the [latest release](../../releases/latest).
2. Unzip it.
3. Double-click `xof5minuteclips.exe`.

Nothing to install. Keep `ffmpeg.exe` and `ffprobe.exe` in the same folder as `xof5minuteclips.exe`.

The first time, Windows may show a blue "Windows protected your PC" box because the app is not signed. Click **More info**, then **Run anyway**.

## Use

1. Open x#of5minuteclips.
2. Drag a video into the window.
3. Your clips are in the folder that opens.

You can drop more than one video at once. They are split one after another. On Windows you can also drag a video straight onto `xof5minuteclips.exe`.

## Good to know

- **No clip is longer than 5:00.** Without re-encoding, a video can only be cut on a keyframe, so each cut goes on the last keyframe at or before the 5 minute mark. Most clips come out at 5:00 or a hair under. If a video has few keyframes, like some screen recordings, clips can be a few seconds short, and you may get one extra clip at the end.
- **The one exception:** a video with no keyframe at all for more than 5 minutes has nowhere to cut. The app still splits it and tells you how many clips ran over.
- **Splitting the same video again overwrites the old clips.**
- **Subtitles are not copied.** Clips keep the video and audio.

## macOS and Linux

There is no download for these yet. You can build it yourself. You need [Rust](https://rustup.rs) and [ffmpeg](https://ffmpeg.org) (`brew install ffmpeg` or `sudo apt install ffmpeg`).

macOS:

```sh
sh make_mac_app.sh
```

This makes `xof5minuteclips.app`.

Linux:

```sh
cargo build --release
```

The app is `target/release/xof5minuteclips`.

## Build on Windows

You only need this if you want to change the code. Install [Rust](https://rustup.rs), then:

```sh
cargo build --release
```

The app is `target\release\xof5minuteclips.exe`. Put `ffmpeg.exe` and `ffprobe.exe` next to it, or install ffmpeg with `winget install ffmpeg` (it comes with ffprobe).

To change the clip length, edit `CLIP_SECONDS` at the top of `src/main.rs`.

## License

MIT. The Windows download also includes ffmpeg, which has its own license. See `THIRD_PARTY.txt`.
