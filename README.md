# Stash Fiyat (Path of Exile 2)

PoE2 oyuncusu için yardımcı araçlar: stash sayma, oyun içinde fiyat bakma, piyasa, ticaret mesajları, harita sayacı, loot filtresi denetimi, stash aramaları, mod listesi, hikâye rehberi ve notlar. Baştan sona Rust ile yazıldı; tek exe, tek pencere, tarayıcı gerekmez.

Ana ekran bir pasif ağaçtır: her düğüm bir araç, çevresindeki küçük noktalar o aracın canlı verisi (sekmelerin değeri, piyasada oynayanlar, son haritalar, bekleyen teklifler). Ortada stash değerin durur. Bir düğüme tıkla, içine gir; **Esc** ağaca döner. Her yerden yazmaya başlayınca ya da **Ctrl+K** ile arama açılır: eşya, sayfa, makro bulur, `2 div + 300 ex` gibi hesapları yapar.

| Sayfa | Ne yapar |
|---|---|
| **Ağaç** | Ana ekran: bütün araçların canlı özeti |
| **Stash** | Public sekmelerini sayar, fiyatları oyunda eşyaların üzerine yazar, toplam değerin geçmişini çizer |
| **Fiyat bak** | Oyunda eşyanın üzerindeyken **Ctrl+D**: fiyat, DPS ve mod tier'ları eşyanın yanında çıkar. Pencerede aranan modları ve sınırları değiştirip yeniden arayabilirsin. |
| **Piyasa** | poe.ninja fiyatları, 7 günlük değişim, favoriler, para çevirme, birleştirince kazandıran yükseltmeler |
| **Ticaret** | Gelen ve giden satın alma mesajları; davet, trade, teşekkür düğmeleri, eşyanın stash'teki yerini gösterme |
| **Haritalar** | Oturumdaki harita sayısı, saatte kaç harita, ortalama süre, ölümler |
| **Loot filtresi** | Filtrenin gizlediği değerli ve gösterdiği ucuz eşyaları bulur, tek tıkla düzeltir |
| **Regex** | Waystone, tablet, relic ve ekipman için stash arama metni (250 karakter sınırıyla) |
| **Modlar** | Bir eşya türüne ve seviyesine gelebilen modlar ve tier'ları |
| **Hikâye** | Perdelere göre bölgeler ve kalıcı ödüllü görevler |
| **Notlar** | Notlar ve `resimler` klasöründeki kopya kâğıtları |

Oyun içi tuşlar (Ayarlar'dan değişir): **Ctrl+D** fiyata bak, **Ctrl+Shift+D** pencereyi öne getir, **F5** hideout'a dön. Yalnızca oyun öndeyken çalışırlar. Tek başına harf ya da rakam ve Ctrl+A/C/V tuş olarak seçilemez. Diğer makrolar tuşsuz gelir. Oyun dili **İngilizce** olmalı.

## Stash sayma

1. Oyunda saymak istediğin sekmeleri **public** yap, ama **fiyat yazma**. Fiyatsız eşya satışa çıkmaz; yine de trade sitesinde görünür ve teklif mesajı gelebilir. Sekmenin tamamına fiyat verirsen o fiyattan ilan olur.
2. Oyun **borderless/windowed** olsun. `stash-fiyat.exe` dosyasını çalıştır; pencere stash'in yanında açılır. İlk açılışta hesap adını (`Isim#1234`) sorar.
3. Pencerede public sekmelerin listelenir. **Saymak istediğin sekmeye tıkla.** Yalnızca seçtiğin sekme fiyatlanır; **Hepsi** tüm sekmeleri birlikte sayar.
4. Oyunda stash'i açıp aynı sekmeye geç: fiyatlar eşyaların üzerinde görünür.

Pencereyi kapatınca program da kapanır; fiyatlar oyunda kalsın istiyorsan küçült.

| Pencerede | İş |
|---|---|
| **Siteden yenile** | Sekmeleri trade sitesinden yeniden okur |
| Fiyatları oyunda göster | Oyunun üstündeki yazıları açar / kapatır. Esc de gizler. |
| Düzen | Sekme quad ise ve yanlış tanındıysa düzelt; seçim hatırlanır |
| Sekme bir klasörün içinde | Klasördeki sekmede ızgara aşağı kayar, işaretle |
| Bu sekmeyi gizle | Sekmeyi listeden ve toplamdan çıkarır; geri almak için "Gizli sekmeler" |
| Ayarlar | Pencere üstte dursun, Esc, tek / üç birim, tuşlar, makrolar, fiyatların yeri, hesap |

Liste en değerliden başlar; başlığa tıklayınca sıralanır, satıra tıklayınca modlar açılır.

Trade sitesi bir sekmeyi göstermiyorsa (sekme public değil, boş ya da siteye henüz düşmemiş) pencere bunu yazar, varsa son bildiği listeyi 30 dakika korur ve sekme gelene kadar 5 dakikada bir yeniden bakar. Sekme seçildiğinde liste 5 dakikadan eskiyse kendiliğinden yenilenir.

Site hız sınırı koyarsa (programı kısa aralıklarla açıp kapatınca olabilir, birkaç dakika sürer) pencere kalan süreyi gösterir ve süre dolunca kendisi okur. Açılışta, site yanıt verene kadar son bilinen sekmeler okunma saatiyle listelenir.

**Klavye kısayolları** kapalı gelir. Ayarlardan açarsan: F6 imlecin altındaki eşyadan açık sekmeyi tanır (public olmayan sekmede yalnızca o eşyayı okur, oyun **İngilizce** olmalı), Shift+F6 tek tek okunanları siler, F7 sıradaki sekme, Shift+F7 yenile, F9 düzen, Shift+F9 klasör, Ctrl+F9 fiyatların yerini ayarla, F10 göster/gizle, Shift+F10 birim, F11 pencereyi öne getir. Tuşlar `config.toml` içinden değişir.

Fiyatlar yığının toplam değeridir. `~` işareti üçten az ilan olduğunu gösterir. 1 divine ve üzeri eşyalar altın çerçeve alır.

## Nasıl çalışıyor

**1. Okuma.** Oyun belleği okunmaz ve görüntü tanıma yapılmaz.
- *Public sekme:* resmi trade sitesi, hesaba ait ilanları sekme adı, x/y konumu ve boyutuyla verir.
- *Özel sekme:* oyunun kendi `Ctrl+C` özelliği. Bir tuş basışı bir kopyalama yapar, fare hareket ettirilmez.

**2. Fiyat.**
- Currency, rune, essence, omen, gem ve unique: poe.ninja piyasa verisi (anında, 30 dakikada bir yenilenir).
- Rare, magic, normal ve listede olmayanlar: `pathofexile.com/trade2` araması. Aynı kategoride, modların en az %80'ini (sonuç azsa %50'sini) %90 değerle taşıyan en ucuz 10 ilan alınır, uç değerler atılır, ortalaması yazılır. Sonuç 6 saat saklanır.
- Sitenin `X-Rate-Limit` başlıklarına uyulur. Site bunların dışında, art arda yaklaşık 30 istekten sonra kendini 10 dakika kapatıyor. Sayım bu yüzden 10 dakikada 12 istekle sınırlıdır: eşya başına yaklaşık 2 dakika. 60 rare'li bir stash iki saat kadar sürer, en umut verici eşyalar önce gelir. Bu sırada oyunda fiyat bakmak çalışır.

**3. Günlük.** Haritalar ve ticaret mesajları, oyunun kendi yazdığı `logs/Client.txt` dosyasından okunur.

**4. Oyuna yazma.** Makrolar ve düğmeler, her basışta oyuna tek bir sohbet satırı ya da arama metni yapıştırır. Kendi kendine hiçbir şey göndermez.

**5. Loot filtresi.** Değişiklikler `.filter` dosyasının başına, iki işaret satırı arasına yazılır; filtrenin kalanına dokunulmaz. Dosyanın önceki hali `cache/filtre-yedek` klasöründe durur. Online takip edilen filtreyi oyun yenilediği için önce kopyası çıkarılır.

**6. Katman.** Tıklamaları oyuna geçiren, oyun ya da pencere öndeyken görünen Win32 katmanı. Pencere de programın kendisidir: ekran kartı gerektirmeden işlemcide çizilir ve yalnızca bir şey değişince yenilenir.

## Bilinen sınırlar

- Uygulama stash'in açık olup olmadığını veya sekme değiştirdiğini kendisi anlayamaz. Oyunda sekme değiştirince pencereden de onu seç; Esc ile gizlenen fiyatlar sekmeye tıklayınca geri gelir.
- Currency gibi özel sekmelerde eşyanın oyundaki yeri bilinmez, fiyatlar yalnızca listede görünür. Aynı adlı sekmeler birleşir.
- Rare fiyatları tahmindir: en ucuz benzer ilanların ortalaması, satış garantisi değil.
- F6 ile okunan büyük eşyalarda etiket, imlecin olduğu karede durur.
- Hesapta 100'den fazla public eşya varsa arama kategorilere bölünür; çok dolu hesaplarda bir kısmı eksik kalabilir.
- Regex kısaltmaları oyun verisinden üretilir; yeni bir yamada geliştirme sürümünün `stash-fiyat veri <klasör>` komutuyla `data/oyun.json` yenilenmeli.
- Loot denetimi eşyayı tek adet ve alan seviyesi 80 varsayar; unique'ler yalnızca bilgi içindir.
- Hikâyedeki 5. ve 6. perde ödülleri tek kaynaktan (theclick.gg) alındı.
- GGG üçüncü taraf araçlara onay vermez; kullanım kendi sorumluluğundadır.

## Geliştirme

```powershell
cargo test --release
```

`stash-fiyat fiyatla esya.txt` bir Ctrl+C metnini fiyatlar, `stash-fiyat onizle cikti.png` katmanı resme çizer, `stash-fiyat kart esya.txt cikti.png` oyundaki fiyat kartını çizer.

Geliştirme derlemesinde `STASH_DENEME` ortam değişkeni bir klasörü gösterirse filtreler ve günlük oradan okunur, gerçek oyuna hiçbir şey yazılmaz (oyun yerine "Path of Exile 2 deneme" başlıklı pencere aranır). `stash-fiyat dene adimlar.txt` arayüzü pencere açmadan kullanır ve ekran görüntüsü alır; adımlar `src/ui/trial.rs` başında yazılı.

`data/bases.tsv` eşya boyutlarını, `data/oyun.json` mod, bölge ve sınıf listelerini içerir; kaynağı [RePoE](https://repoe-fork.github.io/poe2/) verileri. PoE Overlay II ve Scalpel yalnızca davranışlarını anlamak için incelendi, kodları kullanılmadı.
