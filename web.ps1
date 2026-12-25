$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    cargo +1.94.0 build --locked --release --target wasm32-unknown-unknown
    if ($LASTEXITCODE) { throw 'WebAssembly-Build fehlgeschlagen' }
    wasm-bindgen target/wasm32-unknown-unknown/release/sunmap.wasm --target web --out-dir target/site --no-typescript
    if ($LASTEXITCODE) { throw 'Web-Bindings fehlgeschlagen' }
    $proj = 'target/site/proj4.js'
    if (!(Test-Path $proj)) {
        Invoke-WebRequest 'https://cdn.jsdelivr.net/npm/proj4@2.15.0/dist/proj4.js' -OutFile $proj
    }
    if ((Get-FileHash $proj).Hash -ne '5C73F2719B0C33C8D8E709FC3D71056B39623D5F9182FB06A7B8E5173CFD8651') {
        throw 'Unerwartete Proj4-Version'
    }
    $pakete = @(
        @('ol.js','ol@10.6.1/dist/ol.js','EB5CEB37F7F15F210E9A9DB54E471B994ED1F3B205AF73C98A7156C95A911B77'),
        @('ol.css','ol@10.6.1/ol.css','ABC8AFD72CC10BD29CC143F443BAE4A6804BD3CB3FB262E6B6A6BC6C924EA34F'),
        @('lucide.js','lucide@0.468.0/dist/umd/lucide.min.js','3411692820CB8D47543F69496AA25FD603A358F4498046F41C508A5A3342210E')
    )
    foreach ($paket in $pakete) {
        $ziel = "target/site/$($paket[0])"
        if (!(Test-Path $ziel)) {
            Invoke-WebRequest "https://cdn.jsdelivr.net/npm/$($paket[1])" -OutFile $ziel
        }
        if ((Get-FileHash $ziel).Hash -ne $paket[2]) { throw "Prüfsumme: $ziel" }
    }
    foreach ($alt in 'target/site/start.js','target/site/stil.css') {
        if (Test-Path $alt) { Remove-Item $alt }
    }
    Copy-Item web/* target/site/ -Force
} finally { Pop-Location }