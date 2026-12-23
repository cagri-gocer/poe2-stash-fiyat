<p align="center"><b>Türkçe</b> · <a href="README.en.md">English</a></p>

<p align="center"><img src="docs/resim/hideout.png" alt="PoE 2 Hermes'in hideout ana ekranı" width="900"></p>

<h1 align="center">PoE 2 Hermes</h1>

<p align="center">Path of Exile 2 için tek programda fiyat bakma, stash sayma, ticaret, harita takibi ve fazlası.<br>
Tek exe, kurulum yok, reklam yok, şifre istemez. Baştan sona Rust.</p>

<p align="center"><a href="https://github.com/cagri-gocer/poe2-hermes/releases/latest"><b>⬇ Son sürümü indir</b></a> · Windows 10/11</p>

## Ne işine yarar?

- **Oyunda bir eşyanın üstüne gel, `Ctrl+D` bas:** oyunun üstünde fiyatı, mod tier'ları ve satıştaki benzerleri çıkar. Aranan modları ve en az/en çok değerlerini değiştirip **Ara** dersin; öbür modlar ve filtreler birer tık uzakta. Currency alırken kaç tane istediğini yaz, hangi satıcıdan kaç tane alacağını göstersin.
- **Stash'in kaç divine, öğren:** public sekmelerini sayar, fiyatları oyunda eşyaların üzerine yazar.
- **Satışları kolaylaştır:** gelen teklif oyunun üstünde bir kart olur; davet et, trade aç, teşekkür et.
- **Haritalarını izle:** saatte kaç harita, ortalama süre, ölümler, stash'inin saatte kaç divine arttığı.

| | |
|---|---|
| ![Fiyat bak](docs/resim/fiyat.png) | ![Stash](docs/resim/stash.png) |
| ![Ticaret](docs/resim/ticaret.png) | ![Haritalar](docs/resim/harita.png) |
| ![Piyasa](docs/resim/piyasa.png) | ![Loot filtresi](docs/resim/filtre.png) |

<p align="center"><img src="docs/resim/panel.png" alt="Oyunun üstünde açılan fiyat ve ilan paneli" width="900"></p>

<p align="center"><img src="docs/resim/teklif.png" alt="Oyundaki teklif paneli" height="330"> &nbsp; <img src="docs/resim/cark.png" alt="Komut çarkı" height="330"></p>

## Kurulum

1. [Son sürüm](https://github.com/cagri-gocer/poe2-hermes/releases/latest) sayfasından **Poe2Hermes.zip** dosyasını indir.
2. Zip'e sağ tıkla, **Tümünü ayıkla** de. Zip'in içinden çalıştırma.
3. **poe2-hermes.exe** dosyasını aç.
4. Windows "bilgisayarınızı korudu" derse: programın dijital imzası olmadığı için bu uyarı çıkar. Dosyayı bu sayfadan indirdiysen **Ek bilgi › Yine de çalıştır**.
5. Açılıştaki kısa tanıtım dili, hesap adını (`İsim#1234`) ve tuşları sorar. Şifre istenmez.

Oyunda iki ayar gerekli: oyun dili **English**, ekran **Windowed Fullscreen** ya da **Windowed**.

**Güncellemek için** yeni zip'teki dosyaları eskilerinin üzerine kopyala; ayarların kalır. Klasörde eski adıyla `stash-fiyat.exe` varsa silebilirsin.

**Kaldırmak için**

1. Loot filtreni programla değiştirdiysen **Loot filtresi › Değiştirdiklerim › Kurallarımın hepsini kaldır** de; yoksa programın filtreye yazdığı bölüm orada kalır. Filtrenin yedekleri program klasöründedir (`cache/filtre-yedek`), klasörle birlikte silinir.
2. Windows'la başlamasını açtıysan Ayarlar'dan kapat.
3. Programı kapat ve klasörünü sil. Başka yerde dosyası kalmaz; kayıtlar için ayrı bir klasör seçtiysen videoların orada durur.

## İlk beş dakika

1. Oyunu aç, bir eşyanın üstüne gel, **Ctrl+D** bas.
2. Stash'ini saydırmak için oyunda bir sekmeyi **public** yap ama **fiyat yazma**. Fiyatsız eşya satışa çıkmaz; yine de trade sitesinde görünür ve teklif mesajı gelebilir.
3. Birkaç dakika bekle, programda **Stash › Siteden yenile** de ve sekmeye tıkla.
4. Oyunda aynı sekmeyi aç: fiyatlar eşyaların üstünde.
5. **F2**'yi basılı tut: komut çarkı açılır. Bir dilimin üstünde bırak.

## Tuşlar

| Tuş | Ne yapar |
|---|---|
| `Ctrl+D` | İmlecin altındaki eşyanın fiyatı, ilanları ve filtreleri (`Esc` kapatır) |
| `Alt+E` | `Ctrl+D` ile aynı. PoE Overlay II açıkken ona bırakılır; hangisinin alacağını Ayarlar'dan seçersin |
| `Ctrl+Shift+D` | Pencereyi öne getirir |
| `Ctrl+Shift+W` | Eşyanın poe2db sayfasını açar |
| `Ctrl+Shift+F` | Eşyayı stash'inde arar |
| `F5` | Hideout'a dön |
| `Ctrl+Shift+R` | Son saniyeleri video olarak saklar (kayıt açıkken) |
| `F2` / `F3` / `F4` / `Ctrl+F2` basılı | Komut, stash araması, not ve sayfa çarkları |
| `Ctrl+K` (pencerede) | Her şeyde ara; `2 div + 300 ex` gibi hesap da yapar |

Son üç dakikada baktığın eşyalar panelin altında pahalıdan ucuza sıralanır.

Hepsi **Ayarlar**'dan değişir ya da kapatılır. Yalnızca oyun öndeyken çalışırlar.

## Sayfalar

İlk açılışta menüde yalnızca sık kullanılanlar görünür; Hikâye, Loot filtresi, Modlar, Kayıtlar ve Notlar **Daha fazla**'nın altındadır.

| Sayfa | İçinde ne var |
|---|---|
| **Hideout** | Ana ekran. Her nesne bir araç; ışığı ve üzerindeki yazı o aracın durumunu gösterir |
| **Stash** | Sekmelerin değeri, eşya listesi, değer geçmişi, oyunda eşya üstü fiyatlar |
| **Fiyat bak** | Fiyat aralığı ve ne kadar güvenilir olduğu, aranan modları değiştirme, ilanlar, fiyat notu kopyalama |
| **Eşya ara** | Trade sitesinde arama, kayıtlı aramalar ve klasörler, paylaşım kodu, yeni ilan nöbeti |
| **Piyasa** | poe.ninja fiyatları, 7 günlük değişim, favoriler, fiyat alarmı, para çevirme |
| **Ticaret** | Teklifler, hazır yanıtlar, sesler, kazanç defteri, istersen Discord bildirimi |
| **Haritalar** | Oturum özeti, harita yolu, günler, nerede ne kadar zaman geçirdiğin |
| **Kayıtlar** | Ölünce ya da tuşa basınca son saniyeler video olur (sen açana kadar kapalı) |
| **Loot filtresi** | Filtrenin gizlediği değerli, gösterdiği ucuz eşyalar; tek tıkla düzeltme |
| **Regex** | Waystone, tablet, relic ve ekipman için stash arama metni |
| **Modlar** | Bir eşyaya gelebilen modlar ve tier'ları |
| **Hikâye** | Perde perde yol, kalıcı ödüller, perde sürelerin |
| **Notlar** | Notlar ve resimler; oyunun üstüne iğnelenir |

Fiyatlar en yeni ligden gelir; başka ligde oynuyorsan oyundaki fiyat panelinin başlığından ya da **Ayarlar › Lig ve fiyat araması**'ndan seç. Hardcore ve Standard da listededir.

Program Türkçe ve İngilizce'dir; Windows'un dilini kendisi seçer, **Ayarlar › Dil ve boyut**'tan değişir.

## Güvenli mi?

- Oyunun belleğini okumaz, fareyi oynatmaz. Oyun dosyalarını değiştirmez; tek istisna, sen istersen loot filtrendir.
- Bir basış, oyuna en çok bir komut gönderir. Kendi kendine mesaj atmaz.
- Loot filtrende değişiklik yaparsan önce yedeğini alır ve yalnızca kendi bölümünü yazar.
- Şifre ya da site çerezi istemez.
- GGG üçüncü taraf araçlara onay vermez; kullanım kendi sorumluluğundadır.

### Neyi okur

- **Panoyu:** tuşa basınca oyuna eşyayı kopyalatır, metni okur ve panondaki eski yazıyı geri koyar.
- **Oyunun günlüğünü** (`Client.txt`): haritalar, ölümler ve ticaret mesajları için.
- **Loot filtreni** ve hangi filtrenin seçili olduğunu.
- **Oyunun penceresini ve açık programların adlarını:** oyunun yerini bulmak ve PoE Overlay II açıksa `Alt+E`'yi ona bırakmak için.
- **Klavyeyi:** oyun öndeyken yalnızca kendi kısayollarını yakalar; bastığın tuşları kaydetmez. Bunu Windows'un klavye kancasıyla yapar; bazı antivirüsler buna uyarı verebilir.
- **Oyunun görüntüsünü ve sesini:** yalnızca kaydı açarsan. Videolar bilgisayarında kalır.

### Ne gönderir, nereye

| Yer | Giden |
|---|---|
| `pathofexile.com` | Aramalar: eşyanın adı, tabanı, modları, lig. Stash'ini okumak için hesap adın |
| `poe.ninja` | Lig adı; fiyat listesi gelir |
| Oyunun resim sunucusu | Eşya resimlerinin adresleri |
| `github.com` | Yeni sürüm sorusu (kapatılabilir) |
| Discord | Yalnızca sen açarsan, kendi kanalına: alıcının adı, eşya, fiyat ve notu |

Hesap adın yalnızca `pathofexile.com`'a gider. Kullanım istatistiği toplanmaz.

### İndirdiğini denetle

Program imzasızdır; bu yüzden Windows, bazen de antivirüsler uyarı verebilir. İndirdiğin dosyanın yayımlananla aynı olduğunu görmek için, dosyanın bulunduğu klasörde PowerShell'de:

```powershell
Get-FileHash Poe2Hermes.zip
```

Çıkan SHA-256 değeri sürüm sayfasındakiyle aynı olmalı (büyük küçük harf fark etmez). Bu, dosyanın bozulmadığını ve değişmediğini gösterir; dijital imzanın yerini tutmaz.

## Sık sorulanlar

**Ctrl+D bir şey yapmıyor.** Oyun dili English mi, ekran Windowed Fullscreen mi? Oyun yönetici olarak açılıyorsa programı da yönetici olarak aç.

**Sekmem listede yok.** Sekme public olmalı ve içinde eşya bulunmalı. Siteye düşmesi birkaç dakika, bazen daha uzun sürer.

**Rare eşyalar neden yavaş sayılıyor?** Trade sitesi az soru kabul eder: 10 eşya birkaç dakika, 40 eşya yarım saatten biraz fazla sürer. Değerli olabilecekler önce sayılır, **Önce say** ile sırayı sen de seçebilirsin; toplam ve "Önce bunları sat" listesi sayım sürerken dolar. Program açık kaldıkça sayım sürer; currency ve unique'ler hemen gelir. Sonraki sayımlar çok daha kısadır, çünkü fiyatlar 6-24 saat saklanır. Tier'ları düşük, muhtemelen ucuz eşyalar aranmaz ve "?" görünür; **Yine de ara** dersen onlar da sayılır.

**Fiyatlar kesin mi?** Rare fiyatları tahmindir, en ucuz benzer ilanlara dayanır. Güven yazısına bak.

**Fiyatlar eşyaların biraz yukarısında.** Sekme klasördeyse "Sekme bir klasörün içinde" kutusunu işaretle.

## Hata bildir

Programda **Ayarlar › Hata raporunu kopyala** de, sonra [buradan bildir](https://github.com/cagri-gocer/poe2-hermes/issues/new/choose). Raporda hesap adın yoktur. Ekran görüntüsünde adın görünüyorsa kapat.

## Geliştiriciler için

Derleme, çalışma mantığı ve bilinen sınırlar: [docs/TEKNIK.md](docs/TEKNIK.md)

<sub>Bu proje Grinding Gear Games ile bağlantılı değildir ve onun tarafından desteklenmez. Path of Exile, Grinding Gear Games'in markasıdır.</sub>
