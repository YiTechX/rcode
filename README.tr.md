# RCode

Bilgisayarında çalışan ve seçtiğin modeli kullanan bir kodlama ajanı. Dosya okuyup yazar, komut çalıştırır, tarayıcı kullanır ve her adımını gösterir. Rust ile yazılmış, yaklaşık 7 MB'lık tek bir program.

[English](README.md)

![RCode'da bir görev: solda adımlar, sağda ajanın denediği sayfa](docs/images/task.tr.png)

## Kurulum

**Windows, macOS, Linux:** sistemine uygun arşivi [Releases](../../releases) sayfasından indir, aç ve `rcode` dosyasını çalıştır.

**Kaynaktan,** [Rust](https://rustup.rs) 1.89 veya yenisiyle:

```sh
cargo build --release
./target/release/rcode
```

RCode penceresini Chrome, Edge veya Chromium ile açar, bunlardan biri kurulu olmalı.

Linux'ta Sandbox modu için `bubblewrap` gerekir. Ubuntu 24.04, kendi getirdiği profil yüklenene kadar [onu engeller](https://github.com/microsoft/vscode/issues/316046):

```sh
sudo apt install bubblewrap apparmor-profiles
sudo install -m 0644 /usr/share/apparmor/extra-profiles/bwrap-userns-restrict /etc/apparmor.d/
sudo apparmor_parser -r /etc/apparmor.d/bwrap-userns-restrict
```

> **Windows programı engelliyor mu?** Dosyalar henüz imzalı değil. *SmartScreen* uyarısında **Ek bilgi > Yine de çalıştır** ile devam edebilirsin. *Akıllı Uygulama Denetimi* ise [tek bir programa izin vermiyor](https://support.microsoft.com/windows/smart-app-control-faq-285ea03d-fa88-4d56-882e-6698afdb7003); bu durumda WSL içinde Linux sürümünü kullan. Denetimi kapatmak bütün bilgisayarın korumasını azaltır, bunu yalnızca zaten kapatmak istiyorsan yap.

## Başlangıç

1. RCode'u aç ve hizmetini seç: Claude, OpenAI, Gemini, OpenRouter, DeepSeek, Grok, GLM, Kimi veya OpenAI ya da Anthropic biçimini kullanan başka bir adres. Ollama ve LM Studio kendiliğinden bulunur, anahtar istemez.
2. Anahtarını yapıştır. RCode anahtarı kontrol eder, hizmetin modellerini gösterir ve seçtiğini dener.
3. Bir klasör seç ya da klasörsüz başla: yeni projeye kullanıcı klasöründeki `rcode-projects` içinde yer açılır.
4. Ne istediğini yaz.

Betikler ve CI için terminalde de çalışır:

```sh
rcode ~/proje -p "başarısız testleri düzelt" --mode turbo
rcode ~/proje -p "/incele main" --json
```

## Modlar

Mod, sana sormadan neler yapılacağını belirler. <kbd>Shift</kbd> <kbd>Tab</kbd> ile istediğin an değiştirebilirsin.

| Mod | Dosyalar | Komutlar | Tarayıcı |
|---|---|---|---|
| **Plan** | yalnızca okur | yalnızca `git status` gibi okuyan komutlar | sayfa açarken sorar, tıklayamaz |
| **Güvenli** | sorar | okuyan komutlar dışında sorar | sorar |
| **Sandbox** | klasör içinde serbest, dışına yazamaz | yalıtılmış ve internetsiz | klasördeki dosyaları açmak dışında sorar |
| **Turbo** | klasör içinde serbest, dışında sorar | riskli olanları sorar | serbest |
| **Tam erişim** | serbest | serbest | serbest |

MCP araçları Tam erişim dışında her modda sorar. Sandbox, Linux'ta `bubblewrap`, macOS'ta `sandbox-exec` kullanır. **Windows'ta yalıtım yok**, bu yüzden orada bu modda her komut için sorulur. Turbo riskli komutları yazılışından tanır; bu kazaları yakalar, kötü niyeti değil. Güvenmediğin bir kod üzerinde çalıştırmadan önce [SECURITY.md](SECURITY.md) dosyasını oku.

![Onay bekleyen bir dosya değişikliği](docs/images/approval.tr.png)

## Komutlar

Mesaj alanına `/` yaz.

| Komut | Ne yapar |
|---|---|
| `/plan <iş>` | kodu okuyup plan çıkarır, hiçbir şeyi değiştirmez |
| `/düzelt [komut]` | komutu çalıştırır, geçene kadar hataları düzeltir |
| `/hedef <koşul>` | koşul sağlanana kadar çalışır, her turda kontrol eder |
| `/incele [dal veya kayıt]` | değişikliklerdeki gerçek hataları bulur |
| `/test [dosya veya konu]` | değişen kod için test yazıp çalıştırır |
| `/tanıt` | projeyi inceleyip `AGENTS.md` hazırlar |
| `/kaydet [mesaj]`, `/pr` | Git'e kaydeder, mesaj yazmazsan o yazar; birleştirme isteğini hazır açar |
| `/geri` | önceki bir mesaja döner, istersen dosyaları da geri alır |
| `/özet`, `/bağlam` | bağlamı boşaltır, neyin doldurduğunu ve maliyetini gösterir |
| `/hatırla <not>` | bu projede hep geçerli olacak bir not ekler |

İngilizce adları ve Türkçe harfsiz yazılışları da çalışır (`/fix`, `/duzelt`). `@` dosya ekler, `!` bir komutu kendin çalıştırıp çıktısını mesaja ekler. `.rcode/commands` klasöründeki her Markdown dosyası da bir komut olur.

**Beceriler,** bir işin nasıl yapılacağını anlatan metinlerdir. Model yalnızca adlarını görür, iş uyunca metni yükler. Hazır gelenler: `browser-use`, `frontend-design`, `threejs`, `threejs-video`, `game`, `video`, `discord-bot`, `publish`, `github`, `data`, `debugging`, `security-review`, `documents`, `skill-creator`. RCode, projedeki ve kullanıcı klasöründeki `.agents/skills` ve `.claude/skills` klasörlerini de bulur. Yenisini eklemek için Ayarlar, Beceriler bölümüne GitHub linkini yapıştır. Ajan becerinin yazdıklarına uyar, bu yüzden yalnızca güvendiğin kişilerinkini ekle.

**MCP sunucuları** yeni araçlar ekler, stdin veya HTTP üzerinden (*Ayarlar > MCP*).

## Sayfayı yapılırken gör

Ajan bir HTML sayfası yazınca ya da başlattığı sunucu cevap verince sayfa **Önizleme** sekmesinde açılır ve her değişikliği izler. `dev` betiği olan projeleri oradan başlatabilirsin. **Göster** düğmesine basıp sayfanın bir yerine veya 3B sahnede bir noktaya tıklayarak neyi kastettiğini anlatırsın; seçicisi, stilleri ve React, Vue ya da Svelte ile yazıldıysa kaynağı mesajınla birlikte gider. Sayfanın hataları altında görünür, yanında düzelttirme düğmesi vardır.

Sunucular arka planda çalışmayı sürdürür. Çıktılarını mesaj alanının üstünden görür, oradan durdurursun.

## Yaptıklarını gözden geçir

Her görev, değişikliklerini fark olarak gösterir. Tek dosyayı ya da hepsini geri alabilir, bir satıra tıklayıp sonraki mesaj için not bırakabilirsin. Git, dosyalar, terminal ve ajanın tarayıcısı aynı panelde. **Ayrı kopyada** açıkken görev kendi Git çalışma kopyasında ve dalında ilerler, böylece aynı anda birkaç görev çalışabilir.

![Biten bir görevin değişiklikleri](docs/images/changes.tr.png)

## Paylaş

Ajanın senin için hazırladığı dosyalar konuşmada kart olarak görünür; resim, ses ve video orada açılır. Görevin menüsünden projeyi zip yapabilir veya konuşmayı her tarayıcıda açılan bir sayfa olarak kaydedebilirsin. Zip'e, Git'in yok saydığı dosyalar ve `.env` gibi genelde anahtar tutan dosyalar girmez. Yine de göndermeden önce ikisine de göz at.

## Hafıza, işçi ajanlar, telefon

"Şunu hatırla" dersen sonraki görevler de bilir. Büyük işler aynı anda çalışan işçi ajanlara bölünebilir; bu daha çok belirteç harcar. Ayarlar, Telefon bölümündeki QR kodla aynı ağdaki telefondan görevleri izleyebilir, mesaj yazabilir, onay verebilir ve durdurabilirsin. Bağlantı şifrelenmez: yalnızca kendi ağında kullan.

## Kendi görünümü

"Temayı pembe yap", "altta yürüyen bir kedi ekle" demen yeter. RCode `~/RCode-tema/custom.css` dosyasını yazar ve pencere hemen değişir. Yeni davranış gerekiyorsa `custom.js` yazar; bu kod pencerenin bütün yetkisine sahip olduğu için önce sana gösterilir ve yalnızca izin verirsen çalışır. Ayarlar, Görünüm bölümünden sıfırlanır.

## Discord durumu

discord.com/developers adresinde RCode adlı bir uygulama aç ve Application ID'sini Ayarlar, Görünüm bölümüne yapıştır. Profilinde neyin görüneceğini sen seçersin; dosya adları ve görevin yazıları hiç gönderilmez.

## Güncellemeler

RCode günde iki kez GitHub'a yeni sürüm var mı diye bakar ve varsa kurar; bir sonraki açılışta geçerli olur. İkisini de Ayarlar, Hakkında bölümünden kapatabilirsin.

## Bellek ve belirteç

| | Özel bellek |
|---|---|
| RCode'un kendisi | 5-6 MB |
| penceresi, kendi profili olan bir Chrome olarak | yaklaşık 190 MB |
| penceresi, zaten açık olan tarayıcında (*Ayarlar > Görünüm*) | yaklaşık 25 MB fazladan |

Linux'ta Chromium ile, görev çalışmazken ölçüldü. Tarayıcının harcadığı miktar sürümüne ve ekranına göre değişir. Ajanın kendi tarayıcısı ve MCP sunucuları gerektiğinde açılır, üç dakika boş kalınca kapanır.

Belirteç harcamamak için RCode talimatlarını ve araç listesini sabit tutar, böylece hizmetin istem önbelleği işe yarar. Eski araç çıktılarını toplu olarak kısaltır, konuşmayı 80.000 belirteçte özetler, geniş aramaları ayrı bir konuşmada ve seçtiysen daha ucuz bir modelle yapar. *Ayarlar > Kullanım* her modelin maliyetini gösterir. *Ayarlar > Model* sayfasında, fiyatı bilinen modeller için mesaj başına harcama sınırı koyabilirsin.

## Verilerin

- Her şey bilgisayarında kalır. RCode'un sunucusu yoktur ve hiçbir veri toplamaz. İstekler seçtiğin hizmete, görevinin kullandığı sayfa ve sunuculara, bir de güncelleme için GitHub'a gider.
- Ayarlar, anahtarlar ve konuşmalar, sisteminin ayar klasöründeki `rcode` dizinindedir. **Anahtarlar şifrelenmez.** Linux ve macOS'ta dosyayı yalnızca senin kullanıcın okuyabilir.
- Pencere, `127.0.0.1` üzerindeki yerel bir sunucuyla konuşur. Sunucu yalnızca her açılışta yeniden üretilen gizli anahtarı taşıyan istekleri kabul eder.

## Bilmende fayda var

- macOS dosyaları otomatik derlenir ve henüz elle denenmedi. WSL'den açılan pencere de öyle.
- Önizleme için Chrome, Edge veya Firefox gerekir. Safari, `.localhost` ile biten adreslerini açmayabilir.
- Araçlar için araç çağırabilen bir model gerekir. Küçük yerel modeller bunda çoğu zaman zorlanır. Ollama'da bağlam uzunluğu en az 32.000 belirteç olmalı.

## Katkı

Derleme ve test için [CONTRIBUTING.md](CONTRIBUTING.md), kodun yapısı için [docs/mimari.md](docs/mimari.md). İlk kez Rust okuyorsan ikincisinden başla.

[MIT](LICENSE). Başkalarına ait yazı tipleri, işaretler ve kütüphaneler [THIRD-PARTY.md](THIRD-PARTY.md) dosyasında.
