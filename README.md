# PoE Wiki Tray

Windows ve macOS için Tauri 2 tabanlı küçük bir system tray/menu bar uygulamasıdır. `https://poe-wiki.gurer.me` adresini varsayılan tarayıcı yerine ayrı bir native Tauri WebView penceresinde gösterir.

Varsayılan global kısayol:

- Windows: `Ctrl + Shift + Space`
- macOS: `Cmd + Shift + Space`

Yapılandırmada kullanılan `CommandOrControl+Shift+Space` ifadesi her platformda yukarıdaki karşılığa dönüşür. Kısayola tekrar basmak pencereyi gösterir veya gizler.

## Proje yapısı

```text
poe-wiki-tray/
├── index.html                         # Yerel ayarlar ekranı
├── package.json                       # Frontend ve Tauri CLI bağımlılıkları
├── package-lock.json                  # npm bağımlılık kilidi
├── bun.lock                           # İsteğe bağlı Bun bağımlılık kilidi
├── src/
│   ├── main.ts                        # Ayarlar ekranı, shortcut yakalama ve IPC çağrıları
│   └── styles.css                     # Ayarlar ekranı stilleri
├── src-tauri/
│   ├── Cargo.toml                     # Rust/Tauri bağımlılıkları
│   ├── Cargo.lock                     # Rust bağımlılık kilidi
│   ├── build.rs
│   ├── tauri.conf.json                # Bundle, CSP ve capability seçimi
│   ├── capabilities/
│   │   └── settings.json              # Yalnızca yerel settings penceresine temel erişim
│   ├── resources/
│   │   └── default-config.json        # İlk çalıştırma yapılandırması
│   ├── icons/                         # Windows ve macOS uygulama ikonları
│   └── src/
│       ├── lib.rs                     # Tray, shortcut, WebView ve config yönetimi
│       └── main.rs                    # Desktop giriş noktası
├── tsconfig.json
└── vite.config.ts
```

## Çalışma biçimi

- Uygulama açıldığında görünür bir pencere oluşturmaz; system tray/menu bar içinde çalışır.
- Tray menüsünde `Pencereyi Aç`, `Pencereyi Gizle`, `Ayarlar` ve `Uygulamadan Çık` seçenekleri bulunur.
- Web sitesi penceresi Rust tarafında, ihtiyaç anında ve yalnızca bir kez oluşturulur.
- Global shortcut ve tray callback'leri pencere işini Tauri async runtime'a aktarır. Bu, Windows'taki senkron WebView2 oluşturma deadlock riskini önler.
- Gizli veya minimize edilmiş pencere geri yüklenir, öne getirilir ve klavye odağı verilir.
- Kullanıcının imleci hangi monitördeyse o monitör aktif kabul edilir. Pencere o monitörün çalışma alanına sığdırılır.
- İlk açılışta pencere ortalanır. Sonraki hareketlerde fiziksel pencere konumu yapılandırmaya kaydedilir; kayıt aktif monitörün alanındaysa yeniden kullanılır.
- Pencerenin kapatma düğmesi pencereyi yok etmez, yalnızca gizler.
- İkinci uygulama süreci resmi single-instance eklentisi tarafından engellenir ve mevcut sürecin penceresi açılır.

## Güvenlik modeli

Uygulamada iki ayrı WebView etiketi vardır:

- `settings`: Uygulamayla paketlenen yerel ayarlar ekranıdır. `settings-capability` yalnızca bu etikete atanır.
- `website`: Uzak HTTPS içeriğidir. Hiçbir capability dosyasında yer almaz ve remote URL capability tanımı yoktur.

Ek korumalar:

- `withGlobalTauri` kapalıdır.
- Uzak WebView Tauri IPC, filesystem, shell, global shortcut veya başka bir plugin izni almaz.
- Rust komutları çağıran pencerenin `settings` etiketini ayrıca doğrular.
- Uzak WebView yalnızca HTTPS üst seviye navigasyonuna izin verir; yeni pencere açma ve dosya indirme istekleri reddedilir.
- Yerel ekran için sıkı production ve development CSP tanımları bulunur.
- Frontend'de filesystem, shell veya opener eklentisi kurulmamıştır.

Capability klasörüne ileride başka dosya eklense bile otomatik etkinleşmemesi için `tauri.conf.json` içinde yalnızca `settings-capability` açıkça seçilmiştir.

## Yapılandırma

İlk çalıştırmada [`src-tauri/resources/default-config.json`](src-tauri/resources/default-config.json) kullanıcı yapılandırma dizinine `config.json` olarak yazılır:

```json
{
  "websiteUrl": "https://poe-wiki.gurer.me",
  "windowWidth": 1920,
  "windowHeight": 1080,
  "alwaysOnTop": true,
  "toggleShortcut": "CommandOrControl+Shift+Space",
  "windowX": null,
  "windowY": null
}
```

Çalışma zamanı dosyaları:

- Windows: `%APPDATA%\me.gurer.poe-wiki-tray\config.json`
- macOS: `~/Library/Application Support/me.gurer.poe-wiki-tray/config.json`

Geçersiz veya bozuk bir dosya bulunursa uygulama onu aynı dizinde `config.invalid.json` adıyla yedekler ve güvenli varsayılanları yeniden oluşturur. URL yalnızca geçerli bir HTTPS adresi olabilir. Boyut sınırları genişlik için `320–7680`, yükseklik için `240–4320` fiziksel pikseldir.

## Gereksinimler

Her iki platformda:

- Rust `1.77.2` veya daha yeni: <https://rustup.rs>
- Node.js 22 LTS veya daha yeni ve npm

Windows:

- Windows 10 veya 11
- Microsoft C++ Build Tools içindeki `Desktop development with C++` workload'u
- WebView2 Runtime (güncel Windows 10/11 kurulumlarında genellikle hazırdır)

macOS:

- macOS 10.15 veya daha yeni
- Xcode Command Line Tools: `xcode-select --install`

## Geliştirme

Windows PowerShell:

```powershell
npm install
npm run tauri dev
```

macOS Terminal:

```bash
npm install
npm run tauri dev
```

Bu depodaki `bun.lock` kullanılarak Bun ile de çalıştırılabilir:

```bash
bun install
bun run tauri dev
```

Yalnızca frontend kontrolü:

```bash
npm run typecheck
npm run build
```

Yalnızca Rust kontrolü:

```bash
cd src-tauri
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
```

## Production build

Tauri masaüstü hedefleri native derlenir; Windows paketi Windows'ta, macOS paketi macOS'ta üretilmelidir.

Windows PowerShell:

```powershell
npm ci
npm run tauri build
```

Her iki Windows installer türünü doğrulamalarla birlikte üretmek için hazır script kullanılabilir:

```powershell
Set-ExecutionPolicy -Scope Process Bypass
.\scripts\build-windows.ps1
```

Script hem WiX `.msi` hem NSIS `-setup.exe` çıktısını oluşturur.

Windows installer çıktıları `src-tauri\target\release\bundle\msi` ve `src-tauri\target\release\bundle\nsis` altında oluşur.

macOS Terminal:

```bash
npm ci
npm run tauri build
```

macOS `.app` ve `.dmg` çıktıları `src-tauri/target/release/bundle/macos` ve `src-tauri/target/release/bundle/dmg` altında oluşur.

Dağıtım için Windows code signing ve Apple Developer ID notarization bilgileri ayrıca CI veya yerel ortam değişkenleriyle sağlanmalıdır. İmzasız yerel build geliştirme ve test için çalışır, ancak işletim sistemi dağıtım sırasında uyarı gösterebilir.

## Resmi Tauri referansları

- [Global Shortcut](https://v2.tauri.app/plugin/global-shortcut/)
- [Single Instance](https://v2.tauri.app/plugin/single-instance/)
- [System Tray](https://v2.tauri.app/learn/system-tray/)
- [Capabilities](https://v2.tauri.app/security/capabilities/)
