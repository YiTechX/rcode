# RCode'un içi

Bu yazı, kodu ilk kez açan ve belki ilk kez Rust okuyan biri için. Teknik özet [architecture.md](architecture.md) dosyasında (İngilizce).

## Tek program, iki yarı

- **Motor** (`src/`, Rust): ajanı çalıştırır. Aynı zamanda yalnızca bu bilgisayardan ulaşılabilen küçük bir web sunucusudur.
- **Arayüz** (`ui/`, düz HTML, CSS ve JavaScript): derlenirken programın içine gömülür ve adres çubuğu olmayan bir Chrome veya Edge penceresinde açılır.

İkisi JSON istekleri ve bir WebSocket ile konuşur. Bu yüzden biri değişmeden öbürü değişebilir. Örneğin `rcode -p "..."` motoru hiç pencere açmadan kullanır.

## Çalıştırmak

```sh
cargo run                 # derler ve açar
cargo run -- ~/projem     # bir klasörle açar; -- işaretinden sonrası rcode'a gider
cargo test                # bütün testler
cargo clippy              # sık yapılan hataları söyler
cargo fmt                 # kodu biçimlendirir
cargo build --release     # dağıtılacak küçük ve hızlı dosya: target/release/rcode
```

`ui/` içinde bir şey değiştirince de yeniden derlemen gerekir, çünkü dosyalar programın içindedir.

## Bir mesajın yolu

1. `composer.js` yazdığını `/api/sessions/ID/send` adresine gönderir.
2. `agent.rs` içindeki `send`, `/düzelt` gibi komutları açar, proje notlarını ekler, mesajı kaydeder.
3. `drive` döngüsü başlar. Bütün ajan aslında bu döngüdür: modele sor, istediği araçları çalıştır, sonuçları geri ver, tekrar sor. Model araç istemeyince biter.
4. Her araç çağrısı iki kapıdan geçer. `tools.rs` içindeki `prepare` çağrının **ne yapacağını** söyler (dosya yazma, komut, tarayıcı). `policy.rs` içindeki `decide` moda bakıp **izin ver, sor veya reddet** der.
5. Sormak gerekiyorsa pencereye onay kartı gider ve döngü cevabı bekler.
6. Olan her şey WebSocket ile pencereye akar; `stream.js` ve `thread.js` çizer.

Kodu okumaya `agent.rs` içindeki `drive` fonksiyonundan başla, sonra `policy.rs` dosyasındaki `decide` fonksiyonuna geç. İkisi kısa ve programın kalbi.

## Karşına çıkacak Rust kavramları

**`Result` ve `?`** Hata verebilen her fonksiyon `Result` döndürür. `let metin = oku(yol)?;` demek "olursa devam et, olmazsa hatayı beni çağırana ver" demektir. Bu programda try/catch yoktur. Kullanıcıya gösterilecek hata `bail!(msg!("...", "..."))` ile verilir.

**`Arc` ve `Mutex`** Aynı veriye birkaç iş aynı anda ulaşır: döngü, pencere, onay kartı. `Arc<Session>` görevi paylaştırır, `Mutex` ise aynı anda tek kişinin dokunmasını sağlar. `s.data.lock().unwrap()` "sıra bende, veriyi ver" demektir; kilit, satır veya süslü parantez bitince kendiliğinden açılır.

> Bu projede en kolay yapılacak hata kilidi elinde tutarken bir daha kilitlemektir, program donar. Önce gerekli değeri değişkene al, sonra devam et:
>
> ```rust
> let baslik = s.data.lock().unwrap().title.clone(); // kilit burada açıldı
> app.notice(baslik);
> ```

**`async` ve `.await`** Modelin cevabı saniyeler sürer. `.await` beklerken programın başka iş yapmasını sağlar. Kilit elindeyken `.await` yazma.

**`match` ve `enum`** `Mode` beş değerden biridir ve `match` hepsini ele almanı ister. Yeni bir mod eklersen derleyici, unuttuğun her yeri tek tek gösterir. Rust'ta değişiklik yapmanın en rahat yanı budur: derleyicinin listesini bitirince iş çoğu zaman bitmiştir.

**`msg!("Türkçe", "English")`** Bizim küçük makromuz. Kullanıcının gördüğü her metin iki dilde yan yana durur. JavaScript tarafında aynısı `L('Türkçe', 'English')`.

## Sık yapılacak değişiklikler

| Ne istiyorsun? | Nereye bakacaksın? |
|---|---|
| Rengi, boşluğu, çizgiyi değiştirmek | `ui/css/base.css` dosyasının başındaki değişkenler |
| Bir metni düzeltmek | Metni ara; Türkçesi ve İngilizcesi yan yanadır |
| Ajanın davranışını değiştirmek | `agent.rs` içindeki `system` fonksiyonu; kısa tut, her istekte gönderilir |
| Slash komutu eklemek | İş başlatıyorsa `commands.rs`, yalnızca pencereyle ilgiliyse `ui/js/commands.js` |
| Beceri eklemek | `skills/<ad>/SKILL.md` ve `skills.rs` başındaki liste |
| Sağlayıcı eklemek | `ui/js/services.js` içindeki `SERVICES` |
| Bir komutu riskli saymak | `policy.rs` içindeki `risky`; altındaki teste de bir örnek ekle |

## Yayınlamak

1. `Cargo.toml` içindeki `version` değerini artır, `CHANGELOG.md` dosyasına ne değiştiğini yaz.
2. `cargo test` çalıştır.
3. Kaydet ve bir etiket gönder:

   ```sh
   git commit -am "0.3.0"
   git tag v0.3.0
   git push origin main v0.3.0
   ```

GitHub gerisini yapar: `.github/workflows/release.yml` Windows, macOS ve Linux dosyalarını derler ve Releases sayfasına taslak olarak koyar. Bakıp yayınlarsın.
