# Teknik belge

[English](TECHNICAL.md) · [Tanıtıma dön](../README.md)

## Derleme

Windows, [Rust](https://rustup.rs) (msvc) ve Visual Studio C++ derleme araçları gerekir.

```powershell
cargo test
```

```powershell
./paketle.ps1
```

`paketle.ps1` programı derler, `Poe2Hermes.zip` ile SHA-256 dosyasını yazar. Zip'e yalnızca exe ve `paket/` içindeki metinler girer; ayarların ve önbelleğin girmez.

## Nasıl çalışıyor

**Okuma.** Oyun belleği okunmaz, görüntü tanıma yapılmaz. Public sekmeler resmi trade sitesinden sekme adı, konum ve boyutla gelir. Tek eşya, oyunun kendi `Ctrl+C` özelliğiyle okunur.

**Fiyat.** Currency, rune, essence, omen, gem ve unique için poe.ninja (30 dakikada bir). Gerisi için `pathofexile.com/trade2` araması: benzer modlu en ucuz ilanlar alınır, uç değerler atılır. Yığın halindeki eşyaya `Ctrl+D` ile bakınca sitenin toplu takas ilanları da sorulur.

**Hız sınırı.** Sitenin `X-Rate-Limit` başlıklarına uyulur. Ölçümle bulunan ikinci sınır da hesaba katılır: yaklaşık 25 soruluk bir depo, dakikada yaklaşık 1,6 yenilenir. Sıra: fiyat bakma, elle arama, sayım ve nöbet.

**Günlük.** Haritalar, bölgeler ve ticaret mesajları oyunun kendi yazdığı `logs/Client.txt` dosyasından okunur.

**Oyuna yazma.** Her basış en çok bir sohbet satırı ya da arama metni yapıştırır.

**Loot filtresi.** Değişiklikler dosyanın başına, iki işaret satırı arasına yazılır. Önceki hali `cache/filtre-yedek` içinde durur.

**Çizim.** Pencere, oyun üstü paneller ve hideout sahnesi ekran kartı istemeden işlemcide çizilir ve yalnızca bir şey değişince yenilenir. Hideout'un kendisi Blender'da modellenip ışıklandırılır: sahne `sanat/hideout.blend` dosyasındadır; `blender -b --factory-startup --python sanat/hideout.py -- hepsi` onu koddan kurar ve her nesnenin ışığını ayrı katman olarak `data/sahne` içine yazar.

**Kısayollar.** Oyun klavyeyi doğrudan okuduğu için `Ctrl+D`'deki `D` karakteri de yürütürdü. Bu yüzden oyun öndeyken yalnızca programın kendi kısayolları oyuna ulaşmadan yakalanır (`WH_KEYBOARD_LL`, `src/window.rs`). Diğer tuşlar olduğu gibi geçer, hiçbiri kaydedilmez. Bazı antivirüsler imzasız bir programda bunu şüpheli bulabilir.

## Dosyalar

| Yer | İçinde |
|---|---|
| `config.toml` | Hesap adı, lig, başlangıç ayarları |
| `cache/` | Ayarlar, notlar, defter, geçmiş, fiyat önbelleği. Ayarlar › Yedek al bunları tek dosyaya koyar |
| `data/` | Oyun verisi ve hideout resimleri; exe'nin içine gömülür |

Oyun yaması sonrası mod verisi: geliştirme sürümünde `poe2-hermes veri <klasör>` komutu `data/oyun.json` dosyasını yeniler.

## Oyunsuz deneme

Geliştirme derlemesinde `STASH_DENEME` bir klasörü gösterirse program filtreleri ve günlüğü oradan okur, gerçek oyuna hiçbir şey yazmaz. `poe2-hermes dene adimlar.txt` arayüzü penceresiz kullanır ve resim alır; adımlar `src/ui/trial.rs` dosyasının başında yazılıdır.

## Bilinen sınırlar

- Program stash'in açık olduğunu ya da sekme değiştirdiğini kendisi anlayamaz; pencereden de aynı sekmeyi seç.
- Currency gibi özel sekmelerde fiyatlar yalnızca listede görünür. Aynı adlı sekmeler birleşir.
- 100'den fazla public eşyası olan hesaplarda bir kısmı eksik kalabilir.
- Yeni ilan nöbeti birkaç dakikada bir sorar. Anlık arama site girişi istediği için yoktur.
- Loot denetimi eşyayı tek adet ve alan seviyesi 80 varsayar.
- 5. ve 6. perde ödülleri tek kaynaktan alındı.

## Kaynaklar

Mod, taban ve bölge verileri [RePoE](https://repoe-fork.github.io/poe2/) (MIT). Kütüphanelerin lisansları `paket/LISANSLAR.txt` içinde. PoE Overlay II ve Scalpel yalnızca özelliklerini anlamak için incelendi; kodları ya da görselleri kullanılmadı.

Bu projenin kendi kodu için henüz bir lisans seçilmedi.
