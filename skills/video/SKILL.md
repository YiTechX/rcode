---
name: video
description: "Making, cutting or converting video, GIF and sound files: recording a web page or game, animated intros, captions, joining clips, smaller files. Use it whenever the result is a video or sound file."
---

# Video and sound

Almost everything here is done with `ffmpeg`. Check first: `ffmpeg -version`. If it is missing, say so and give the command for this system (`winget install Gyan.FFmpeg`, `brew install ffmpeg`, `sudo apt install ffmpeg`) instead of installing it unasked. A new terminal may be needed afterwards.

Look at the material before you cut: `ffprobe -v error -show_entries stream=codec_type,codec_name,width,height,r_frame_rate:format=duration -of default=nw=1 in.mp4`.

## Never lose the original
Write to a new file, never over the source. Use `-n` so that ffmpeg does not overwrite, and it does not stop to ask either.

## Common work
- **Plays everywhere:** `-c:v libx264 -crf 20 -preset medium -pix_fmt yuv420p -c:a aac -movflags +faststart`. Without `yuv420p` many players show nothing. Width and height must be even: `-vf "scale=trunc(iw/2)*2:trunc(ih/2)*2"`.
- **Cut:** `-ss 5 -to 12 -i in.mp4` with new encoding is exact. With `-c copy` it is instant, but starts at the nearest key frame.
- **Join:** same size, rate and codec: a list file with `file 'a.mp4'` lines and `-f concat -safe 0 -i list.txt -c copy`. Different: the `concat` filter after `scale`, `fps` and `setsar=1`.
- **Below a size limit,** such as 10 MB for a chat: bit rate = size in bits / seconds, minus sound, then two passes. For long clips lower the resolution first.
- **GIF:** `-vf "fps=15,scale=640:-1:flags=lanczos,split[a][b];[a]palettegen[p];[b][p]paletteuse"`. Longer than about 8 s an MP4 is much smaller and better.
- **Captions:** write an `.srt` in UTF-8, then `-vf subtitles=file.srt`. On Windows run it in the folder of the file, because `C:` breaks the filter.
- **Sound:** `-af loudnorm=I=-16:TP=-1.5` for even loudness, `afade` at start and end.

## Recording a page or a game
Do not film the screen in real time; it drops frames. Make time a value:
1. Give the page a function `renderAt(seconds)` that draws exactly that moment, with no clock and with fixed random numbers.
2. A small script opens the page in the browser that is installed (`playwright-core` or `puppeteer-core` with its path), calls `renderAt(i / 60)` and takes a screenshot of each frame into a temporary folder.
3. `ffmpeg -framerate 60 -i f%05d.png` and the settings above. Remove the frames afterwards.

For a game that cannot do this, `canvas.captureStream(60)` with `MediaRecorder` gives a WebM in real time. Script the player's moves, so that something happens.

## Making it worth watching
Decide length, shape (16:9, or 9:16 for phones) and the one thing to show. Begin with the best moment, not with a logo. One idea per shot, 2 to 4 s each. Text large, short, and long enough on screen to be read twice.

## Checking
You cannot watch it, so look at pictures: `ffmpeg -i out.mp4 -vf "fps=1,scale=320:-1,tile=4x4" -frames:v 1 sheet.png`, then read `sheet.png`. Check duration, size and sound track with `ffprobe`. Say that you checked still pictures, not the motion or the sound.
