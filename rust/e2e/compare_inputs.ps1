# Test fixture only. Use a separate pwsh process for each mode to compare working sets.
# cargo build --locked --example input_probe -p commit-bird-ai
param([Parameter(Mandatory)][ValidateSet('mixed','split')] [string]$Mode)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Speech
function New-ReviewFixture([string]$Voice,[string]$Phrase,[int]$Lead) {
    $stream=[IO.MemoryStream]::new()
    $engine=[System.Speech.Synthesis.SpeechSynthesizer]::new()
    try {
        $engine.SelectVoice($Voice)
        $format=[System.Speech.AudioFormat.SpeechAudioFormatInfo]::new(16000,16,1)
        $engine.SetOutputToAudioStream($stream,$format)
        $engine.Speak($Phrase)
        return [Convert]::ToBase64String([byte[]]([byte[]]::new($Lead)+$stream.ToArray()+[byte[]]::new(16000)))
    } finally { $engine.Dispose(); $stream.Dispose() }
}
$phrases=@('run the staging checks','review the launch notes')
$tracks=@((New-ReviewFixture 'Microsoft David Desktop' $phrases[0] 0),(New-ReviewFixture 'Microsoft Zira Desktop' $phrases[1] 11200))
$probe=Join-Path $PSScriptRoot '../target/debug/examples/input_probe.exe'
$waves=$tracks | & $probe "--$Mode"
if ($LASTEXITCODE) {throw 'Audio fixture failed'}
$cpu=(Get-Process -Id $PID).CPU
$timer=[Diagnostics.Stopwatch]::StartNew()
$seconds=0
$words=@()
foreach ($wave in $waves) {
    $bytes=[Convert]::FromBase64String($wave)
    $seconds+=($bytes.Length-44)/32000
    $stream=[IO.MemoryStream]::new($bytes)
    $engine=[System.Speech.Recognition.SpeechRecognitionEngine]::new([cultureinfo]'en-US')
    try{
        $choices=[System.Speech.Recognition.Choices]::new([string[]]$phrases)
        $engine.LoadGrammar([System.Speech.Recognition.Grammar]::new([System.Speech.Recognition.GrammarBuilder]::new($choices)))
        $engine.SetInputToWaveStream($stream)
        while($null -ne ($result=$engine.Recognize())) { $words+=($result.Text.ToLowerInvariant() -split ' ') }
    }finally{$engine.Dispose();$stream.Dispose()}
}
$timer.Stop()
$proc=Get-Process -Id $PID
$expected=[Collections.Generic.List[string]]::new([string[]](($phrases -join ' ') -split ' '))
$extra=0
foreach($word in $words){if(!$expected.Remove($word)){$extra++}}
[pscustomobject]@{Mode=$Mode;Seconds=$seconds;Recognized=($words -join ' ');Missing=$expected.Count;Extra=$extra;LatencyMs=$timer.ElapsedMilliseconds;CpuMs=[math]::Round(($proc.CPU-$cpu)*1000);PeakMiB=[math]::Round($proc.PeakWorkingSet64/1MB,1)}
