# Genere les medias de test synthetiques dans bench/media (voir bench/media/README.md).
# Demande un ffmpeg avec libx264 : outil de generation seulement, jamais livre avec l'app.

$ErrorActionPreference = "Stop"
$root = Resolve-Path (Join-Path $PSScriptRoot "..")
$out = Join-Path $root "bench\media"
New-Item -ItemType Directory -Force $out | Out-Null

# Cherche dans le PATH un ffmpeg qui a libx264 (le build LGPL de .deps ne l'a pas).
$ffmpeg = Get-Command ffmpeg -All -ErrorAction SilentlyContinue | Where-Object {
    (& $_.Source -hide_banner -encoders 2>$null | Select-String "libx264") -ne $null
} | Select-Object -First 1
if (-not $ffmpeg) { throw "Aucun ffmpeg avec libx264 dans le PATH (winget install Gyan.FFmpeg.Essentials)" }
$ff = $ffmpeg.Source
Write-Host "ffmpeg : $ff"

function New-TestMedia([string]$name, [string[]]$ffArgs) {
    $target = Join-Path $out $name
    if (Test-Path $target) { Write-Host "ok  $name (deja present)"; return }
    Write-Host "... $name"
    & $ff -hide_banner -loglevel error -y @ffArgs $target
    if ($LASTEXITCODE -ne 0) { throw "echec de generation de $name" }
}

$beep = "sine=frequency=1000:sample_rate=48000,volume='if(lt(mod(t,1),0.1),1,0)':eval=frame"

New-TestMedia "test-4k30-h264.mp4" @(
    "-f", "lavfi", "-i", "testsrc2=size=3840x2160:rate=30",
    "-f", "lavfi", "-i", $beep,
    "-t", "120", "-c:v", "libx264", "-preset", "veryfast", "-profile:v", "high", "-pix_fmt", "yuv420p", "-b:v", "45M",
    "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart")

New-TestMedia "test-1080p60-h264.mp4" @(
    "-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=60",
    "-f", "lavfi", "-i", $beep,
    "-t", "30", "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-b:v", "12M",
    "-c:a", "aac", "-b:a", "192k")

# Lecture à haute cadence (0.3) : 4K60 et 1080p120.
New-TestMedia "test-4k60-h264.mp4" @(
    "-f", "lavfi", "-i", "testsrc2=size=3840x2160:rate=60",
    "-f", "lavfi", "-i", $beep,
    "-t", "30", "-c:v", "libx264", "-preset", "veryfast", "-profile:v", "high", "-pix_fmt", "yuv420p", "-b:v", "60M",
    "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart")

New-TestMedia "test-1080p120-h264.mp4" @(
    "-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=120",
    "-f", "lavfi", "-i", $beep,
    "-t", "30", "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-b:v", "25M",
    "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart")

New-TestMedia "test-sync.mp4" @(
    "-f", "lavfi", "-i", "color=c=black:size=1920x1080:rate=30,drawbox=c=white:t=fill:enable='lt(mod(t,1),0.1)'",
    "-f", "lavfi", "-i", $beep,
    "-t", "60", "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p",
    "-c:a", "aac", "-b:a", "192k")

New-TestMedia "test-1080p60-noaudio.mp4" @(
    "-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=60",
    "-t", "30", "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-b:v", "12M")

# PNG avec transparence : fond transparent, carre orange semi-transparent.
New-TestMedia "test-logo-alpha.png" @(
    "-f", "lavfi", "-i", "color=c=orange@0.6:size=384x384,format=rgba,pad=512:512:64:64:color=black@0.0",
    "-frames:v", "1")

# Musique MP3 a 44,1 kHz (teste aussi le resampling vers 48 kHz).
# Camescope AVCHD (.MTS) : MPEG-TS, H.264 1080i entrelace, AC-3, horloge qui commence a ~1 h.
New-TestMedia "test-avchd.mts" @(
    "-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=50", "-f", "lavfi", "-i", "sine=frequency=1000:sample_rate=48000",
    "-t", "20", "-vf", "tinterlace=interleave_top,setfield=tff", "-c:v", "libx264", "-flags", "+ildct+ilme",
    "-x264opts", "tff=1", "-g", "12", "-bf", "2", "-pix_fmt", "yuv420p", "-c:a", "ac3", "-b:a", "256k",
    "-output_ts_offset", "3600", "-f", "mpegts")

New-TestMedia "test-music.mp3" @(
    "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=44100",
    "-t", "60", "-c:a", "libmp3lame", "-b:a", "192k")

# MP3 avec pochette (flux image ATTACHED_PIC) et tags : doit rester un media audio.
New-TestMedia "test-music-cover.mp3" @(
    "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=44100", "-f", "lavfi", "-i", "color=c=red:size=300x300",
    "-map", "0:a", "-map", "1:v", "-frames:v", "1", "-t", "10", "-c:a", "libmp3lame", "-b:a", "128k",
    "-c:v", "mjpeg", "-disposition:v", "attached_pic", "-metadata", "title=Titre", "-metadata", "artist=Artiste")

# Cadence variable : des frames a intervalles irreguliers, comme un smartphone.
New-TestMedia "test-vfr.mp4" @(
    "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=60,select='not(mod(n\,3))+not(mod(n\,5))'",
    "-t", "20", "-fps_mode", "vfr", "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p")

# Facon iPhone : 4K HEVC 10 bits HDR HLG, filmee a la verticale (rotation dans les metadonnees).
$iphone = Join-Path $out "test-iphone-hevc10-hlg.mov"
if (-not (Test-Path $iphone)) {
    $raw = Join-Path $out "iphone-raw.mov"
    New-TestMedia "iphone-raw.mov" @(
        "-f", "lavfi", "-i", "testsrc2=size=3840x2160:rate=30",
        "-f", "lavfi", "-i", $beep,
        "-t", "10", "-c:v", "libx265", "-preset", "ultrafast", "-pix_fmt", "yuv420p10le",
        "-x265-params", "colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc:log-level=error",
        "-color_primaries", "bt2020", "-color_trc", "arib-std-b67", "-colorspace", "bt2020nc",
        "-tag:v", "hvc1", "-c:a", "aac", "-b:a", "192k")
    # -display_rotation est une option d'entree, sens anti-horaire : -90 = pivoter de 90 deg horaire.
    & $ff -hide_banner -loglevel error -y -display_rotation:v:0 -90 -i $raw -c copy $iphone
    if ($LASTEXITCODE -ne 0) { throw "echec de generation de test-iphone-hevc10-hlg.mov" }
    Remove-Item $raw
    Write-Host "ok  test-iphone-hevc10-hlg.mov"
}

# Interview parlee (M5) : voix de synthese francaise (SAPI), 8 silences de 0,8 a 2 s et
# des hesitations (« euh »). Sert aux tests de transcription et de suppression des silences.
$interview = Join-Path $out "test-interview.wav"
if (-not (Test-Path $interview)) {
    Add-Type -AssemblyName System.Speech
    $synth = New-Object System.Speech.Synthesis.SpeechSynthesizer
    $voice = $synth.GetInstalledVoices() | Where-Object { $_.VoiceInfo.Culture.Name -like "fr*" } | Select-Object -First 1
    if ($voice) {
        $ssml = @"
<speak version="1.0" xmlns="http://www.w3.org/2001/10/synthesis" xml:lang="fr-FR">
Bonjour et bienvenue dans cette interview de test.<break time="1200ms"/>
Aujourd'hui, euh, nous allons parler du montage video.<break time="900ms"/>
Le montage, c'est l'art de choisir les bons moments.<break time="1500ms"/>
Il faut, euh, couper les silences et garder le rythme.<break time="800ms"/>
Une bonne interview respire, mais elle ne traine pas.<break time="2000ms"/>
Les hesitations sont naturelles, euh, mais on peut les retirer.<break time="1000ms"/>
Le logiciel detecte la parole et propose les coupes.<break time="1300ms"/>
L'utilisateur garde toujours le dernier mot.<break time="1100ms"/>
Merci de nous avoir ecoutes, et a bientot.
</speak>
"@
        $synth.SelectVoice($voice.VoiceInfo.Name)
        $format = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(48000, [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen, [System.Speech.AudioFormat.AudioChannel]::Mono)
        $synth.SetOutputToWaveFile($interview, $format)
        $synth.SpeakSsml($ssml)
        $synth.Dispose()
        Write-Host "ok  test-interview.wav"
    } else {
        Write-Host "--  test-interview.wav ignore : pas de voix francaise installee"
    }
}

$corrupt = Join-Path $out "corrupt.mp4"
if (-not (Test-Path $corrupt)) {
    $bytes = [System.IO.File]::ReadAllBytes((Join-Path $out "test-1080p60-h264.mp4"))
    [System.IO.File]::WriteAllBytes($corrupt, $bytes[0..([Math]::Min(200000, $bytes.Length - 1))])
    Write-Host "ok  corrupt.mp4"
}

Write-Host "Medias de test prets dans $out"
