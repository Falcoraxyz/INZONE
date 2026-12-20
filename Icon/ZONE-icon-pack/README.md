# ZONE icon pack

Sumber: logo ZONE. Icon utama memakai lambang saja (tanpa tulisan) supaya tetap jelas di ukuran kecil.

| Folder | Isi | Dipakai untuk |
|---|---|---|
| 00-master | zone-icon-1024.png, versi dengan tulisan ZONE, lambang transparan | file sumber, store listing, desain ulang |
| ios/AppIcon.appiconset | semua ukuran iPhone/iPad + 1024 App Store + Contents.json | Xcode: tarik folder ke Assets.xcassets |
| android/res | mipmap mdpi-xxxhdpi, adaptive icon (foreground + background hitam), round icon | Android Studio: salin folder res/ ke app/src/main/ |
| android/playstore-icon-512.png | 512x512 | Google Play Console |
| web | favicon.ico, 16/32/48, apple-touch-icon, 192/512, maskable, site.webmanifest, head-snippet.html | website / PWA |
| desktop | zone.ico (Windows), zone.icns (macOS), PNG 32-512 | Electron, Windows, macOS |
| png-all-sizes | PNG kotak 16 sampai 1024 | kebutuhan lain (Flutter, React Native, Unity, dll) |

Catatan:
- iOS: PNG 1024 tidak punya alpha (syarat App Store). iOS membulatkan sudutnya sendiri, jadi jangan dibulatkan manual.
- Android adaptive: lambang berada di dalam safe zone, background hitam (#000000) di ic_launcher_background.xml. Tag monochrome sudah ada untuk themed icons (Android 13+).
- Untuk Flutter: pakai zone-icon-1024.png dengan paket flutter_launcher_icons.
