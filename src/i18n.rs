//! The interface's words, in the user's language.
//!
//! English is the source: every label is written in English in the drawing
//! code and passed through [`tr`], which returns it unchanged unless a
//! translation exists. Indonesian is the first translation. The language is
//! read from the prefs once per frame and kept in a thread-local, so drawing
//! code asks for a word without carrying a language argument through every
//! function.

use std::cell::Cell;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Lang {
    #[default]
    English,
    Indonesian,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::English, Lang::Indonesian];

    /// Its own name, in its own language: these are never translated.
    pub fn label(self) -> &'static str {
        match self {
            Lang::English => "English",
            Lang::Indonesian => "Bahasa Indonesia",
        }
    }
}

thread_local! {
    static LANGUAGE: Cell<Lang> = const { Cell::new(Lang::English) };
}

/// Choose the language for what is drawn from now on.
pub fn set_language(lang: Lang) {
    LANGUAGE.with(|l| l.set(lang));
}

pub fn language() -> Lang {
    LANGUAGE.with(|l| l.get())
}

/// The word to show, in the language chosen. For a phrase known at compile
/// time; dynamic text uses [`tr_any`].
pub fn tr(text: &'static str) -> &'static str {
    tr_any(text)
}

/// Like [`tr`], for any borrowed text: the Indonesian when the exact phrase is
/// in the table, the text itself otherwise. The result borrows no longer than
/// the input.
pub fn tr_any(text: &str) -> &str {
    match language() {
        Lang::English => text,
        Lang::Indonesian => indonesian(text).unwrap_or(text),
    }
}

fn indonesian(text: &str) -> Option<&'static str> {
    INDONESIAN
        .iter()
        .find(|(english, _)| *english == text)
        .map(|(_, translated)| *translated)
}

/// The English source and its Indonesian. One line per phrase; the same
/// English must not appear twice.
const INDONESIAN: &[(&str, &str)] = &[
    // ----- The column -----
    ("activity", "aktivitas"),
    ("workspaces", "ruang kerja"),
    ("Workspace", "Ruang kerja"),
    ("New workspace", "Ruang kerja baru"),
    ("Close workspace", "Tutup ruang kerja"),
    ("New tab", "Tab baru"),
    ("Close tab", "Tutup tab"),
    ("Mute tab", "Bisukan tab"),
    ("Unmute tab", "Nyalakan suara tab"),
    ("Show the column (Tab)", "Tampilkan kolom (Tab)"),
    ("Fold the column (Tab)", "Lipat kolom (Tab)"),
    ("Maximize", "Perbesar"),
    ("Minimize", "Perkecil"),
    ("Restore", "Pulihkan"),
    ("Close", "Tutup"),
    ("Menu", "Menu"),
    ("History (Ctrl+H)", "Riwayat (Ctrl+H)"),
    ("Downloads (Ctrl+J)", "Unduhan (Ctrl+J)"),
    ("Bookmarks", "Markah"),
    ("Settings (Ctrl+,)", "Pengaturan (Ctrl+,)"),
    ("New Tab", "Tab Baru"),
    // ----- The page, field and strips -----
    (
        "a quiet browser · type an address or a few words",
        "browser tenang · ketik alamat atau beberapa kata",
    ),
    ("search or enter address", "cari atau masukkan alamat"),
    ("switch to a tab", "pindah ke tab"),
    ("no tabs to switch to", "tidak ada tab untuk dipindah"),
    ("Find in page", "Cari di halaman"),
    ("Close find (Esc)", "Tutup pencarian (Esc)"),
    ("Next match (Enter)", "Hasil berikutnya (Enter)"),
    ("Previous match (Shift+Enter)", "Hasil sebelumnya (Shift+Enter)"),
    ("Hide something", "Sembunyikan sesuatu"),
    (
        "Click anything on the page to make it gone from this site, before it can appear again.",
        "Klik apa pun di halaman untuk menghilangkannya dari situs ini, sebelum muncul lagi.",
    ),
    ("An agent asks to", "Agen meminta untuk"),
    ("Allow", "Izinkan"),
    ("Deny", "Tolak"),
    ("Cancel", "Batal"),
    ("read the page", "baca halaman"),
    ("open", "buka"),
    ("click", "klik"),
    ("type", "ketik"),
    ("into", "ke"),
    ("scroll", "gulir"),
    ("the page", "halaman"),
    ("down", "ke bawah"),
    ("up", "ke atas"),
    ("[ctrl+t] new tab   [ctrl+l] address   [ctrl+shift+t] reopen closed",
     "[ctrl+t] tab baru   [ctrl+l] alamat   [ctrl+shift+t] buka lagi yang tertutup"),
    ("[ctrl+k] switch tab   [ctrl+,] settings",
     "[ctrl+k] pindah tab   [ctrl+,] pengaturan"),
    ("[ctrl+t] new tab   [ctrl+shift+n] private   [ctrl+l] address",
     "[ctrl+t] tab baru   [ctrl+shift+n] privat   [ctrl+l] alamat"),
    ("[ctrl+k] switch tab   [ctrl+shift+h] hide something   [ctrl+,] settings",
     "[ctrl+k] pindah tab   [ctrl+shift+h] sembunyikan sesuatu   [ctrl+,] pengaturan"),
    ("[enter] switch to the tab   [esc] put it away",
     "[enter] pindah ke tab   [esc] tutup"),
    ("[enter] open   [esc] put it away",
     "[enter] buka   [esc] tutup"),
    ("| split right · - split down · h/j/k/l focus · x close pane · c new tab · w close tab · m music · esc",
     "| belah kanan · - belah bawah · h/j/k/l pindah · x tutup pane · c tab baru · w tutup tab · m musik · esc"),
    (
        "leaves nothing in your history · closes clean",
        "tidak meninggalkan jejak di riwayat · tertutup bersih",
    ),
    ("PRIVATE", "PRIVAT"),
    ("private", "privat"),
    // ----- Settings -----
    ("Theme", "Tema"),
    ("The frame and the pages follow.", "Bingkai dan halaman mengikuti."),
    ("Language", "Bahasa"),
    ("The words in the interface.", "Kata-kata di antarmuka."),
    ("System", "Sistem"),
    ("Light", "Terang"),
    ("Dark", "Gelap"),
    ("Reading width", "Lebar mode baca"),
    ("How wide the article sits.", "Seberapa lebar artikel ditampilkan."),
    ("Reading text size", "Ukuran teks mode baca"),
    ("The article's text.", "Teks artikelnya."),
    ("Narrow", "Sempit"),
    ("Normal", "Normal"),
    ("Wide", "Lebar"),
    ("Small", "Kecil"),
    ("Large", "Besar"),
    ("Direct", "Langsung"),
    ("Local HTTP", "HTTP lokal"),
    ("Check connection", "Cek koneksi"),
    ("Checking the connection…", "Memeriksa koneksi…"),
    ("Connected as", "Terhubung sebagai"),
    ("Connection check failed", "Cek koneksi gagal"),
    ("Check for updates", "Cek pembaruan"),
    ("Checking for updates…", "Memeriksa pembaruan…"),
    ("INZONE is up to date", "INZONE sudah versi terbaru"),
    ("Couldn't check for updates", "Tidak bisa memeriksa pembaruan"),
    ("No update address is set (INZONE_UPDATE_URL)", "Alamat pembaruan belum diatur (INZONE_UPDATE_URL)"),
    ("Already checking for updates", "Sedang memeriksa pembaruan"),
    ("Search engine", "Mesin pencari"),
    ("Used when what you type isn't an address.", "Dipakai saat yang kamu ketik bukan alamat."),
    ("Suggestions in the field", "Saran di kolom alamat"),
    ("Open tabs, history and bookmarks answer as you type. Nothing leaves the PC.", "Tab terbuka, riwayat, dan markah menjawab saat kamu mengetik. Tidak ada yang keluar dari PC."),
    ("Suggestions from your search engine", "Saran dari mesin pencarimu"),
    ("Partial searches are sent to the engine as you type - never in private tabs, and never addresses, paths, emails or long keys. Off unless you turn it on.", "Pencarian sebagian dikirim ke mesin saat kamu mengetik - tidak pernah di tab privat, dan tidak pernah alamat, path, email, atau kunci panjang. Mati kecuali kamu menyalakannya."),
    ("Save passwords and fill forms", "Simpan sandi dan isi formulir"),
    ("Kept in this PC's WebView2 profile, encrypted by Windows. Nothing leaves the machine; Clear cookies & data wipes it.", "Disimpan di profil WebView2 PC ini, dienkripsi Windows. Tidak ada yang keluar dari mesin; Hapus cookie & data menghapusnya."),
    ("Let coding agents use INZONE", "Izinkan agen koding memakai INZONE"),
    ("A local MCP bridge (inzone.exe --mcp) can read pages and act. Every action that touches a tab or page still shows Allow / Deny in the window.", "Jembatan MCP lokal (inzone.exe --mcp) bisa membaca halaman dan bertindak. Setiap aksi yang menyentuh tab atau halaman tetap menampilkan Izinkan / Tolak di jendela."),
    ("Block ads and trackers", "Blokir iklan dan pelacak"),
    ("Hides the usual ad slots before the page paints and strips tracking parameters from addresses. Off for one site if something breaks.", "Menyembunyikan slot iklan biasa sebelum halaman tampil dan membuang parameter pelacak dari alamat. Mati untuk satu situs jika ada yang rusak."),
    ("Cookies and site data", "Cookie dan data situs"),
    ("Clear cookies, site storage and cached files. Open tabs stay where they are.", "Hapus cookie, penyimpanan situs, dan file cache. Tab yang terbuka tetap di tempatnya."),
    ("Reopen tabs from your last session", "Buka lagi tab dari sesi terakhir"),
    ("Private tabs and blank ones are never remembered. Restored tabs wait to load until you click them.", "Tab privat dan tab kosong tidak pernah diingat. Tab yang dipulihkan menunggu dimuat sampai kamu klik."),
    ("Keep the column open", "Biarkan kolom terbuka"),
    ("Tab or Ctrl+S folds it away.", "Tab atau Ctrl+S melipatnya."),
    ("Proxy", "Proxy"),
    ("Empty is a direct connection. http://host:port or socks5://host:port.", "Kosong berarti koneksi langsung. http://host:port atau socks5://host:port."),
    ("User agent", "User agent"),
    ("Empty keeps the normal one. Some sites serve different pages to different browsers.", "Kosong memakai yang normal. Sebagian situs menyajikan halaman berbeda untuk browser berbeda."),
    ("Appearance", "Tampilan"),
    ("Search", "Pencarian"),
    ("Privacy", "Privasi"),
    ("Tabs", "Tab"),
    ("Shortcuts", "Pintasan"),
    ("Network", "Jaringan"),
    ("Extensions", "Ekstensi"),
    ("Turn the extension on first", "Nyalakan ekstensinya dulu"),
    ("This extension has no page to open", "Ekstensi ini tidak punya halaman untuk dibuka"),
    ("The extension is still loading", "Ekstensi masih dimuat"),
    ("Opening the extension…", "Membuka ekstensi…"),
    ("Extension pages", "Halaman ekstensi"),
    ("Chrome Web Store extensions, loaded into every page", "Ekstensi Chrome Web Store, dimuat di tiap halaman"),
    ("Open a Chrome Web Store page and press Add to Chrome, or press Add extension below.", "Buka halaman Chrome Web Store lalu tekan Add to Chrome, atau tekan Tambah ekstensi di bawah."),
    ("1 extension", "1 ekstensi"),
    ("extensions", "ekstensi"),
    ("on", "aktif"),
    ("off", "mati"),
    ("No extensions yet", "Belum ada ekstensi"),
    ("Install an extension", "Pasang ekstensi"),
    ("About", "Tentang"),
    // ----- The menu and the panels -----
    ("Commands for the window and the page in front", "Perintah untuk jendela dan halaman di depan"),
    ("New private tab", "Tab privat baru"),
    ("Back", "Mundur"),
    ("Forward", "Maju"),
    ("Reload", "Muat ulang"),
    ("Reading mode", "Mode baca"),
    ("Exit reading mode", "Keluar mode baca"),
    ("Float the video", "Apungkan video"),
    ("What is hidden here", "Apa yang tersembunyi di sini"),
    ("Bookmark this page", "Markah halaman ini"),
    ("Remove bookmark", "Hapus markah"),
    ("Pin tab", "Sematkan tab"),
    ("Unpin tab", "Lepas sematan tab"),
    ("Duplicate tab", "Duplikat tab"),
    ("Remove from group", "Keluarkan dari grup"),
    ("New tab group", "Grup tab baru"),
    ("Move to next workspace", "Pindah ke ruang kerja berikutnya"),
    ("Rename workspace", "Ganti nama ruang kerja"),
    ("Collapse or expand", "Lipat atau buka"),
    ("Rename group", "Ganti nama grup"),
    ("Change colour", "Ganti warna"),
    ("Ungroup tabs", "Lepas grup tab"),
    ("Move out of group", "Pindah ke level atas"),
    ("Open in new window", "Buka di jendela baru"),
    ("History", "Riwayat"),
    ("Downloads", "Unduhan"),
    ("Settings", "Pengaturan"),
    ("Open downloads folder", "Buka folder unduhan"),
    ("Close (Esc)", "Tutup (Esc)"),
    ("Hidden here", "Tersembunyi di sini"),
    ("Make INZONE yours. Changes save as you make them.", "Jadikan INZONE milikmu. Perubahan langsung tersimpan."),
    ("Nothing saved yet", "Belum ada yang disimpan"),
    ("1 saved page", "1 halaman tersimpan"),
    ("saved pages", "halaman tersimpan"),
    ("No pages visited yet", "Belum ada halaman dikunjungi"),
    ("1 page", "1 halaman"),
    ("pages", "halaman"),
    ("Files land in your Downloads folder", "File masuk ke folder Unduhanmu"),
    ("1 download", "1 unduhan"),
    ("downloads", "unduhan"),
    ("Rules for", "Aturan untuk"),
    ("applied before the page paints", "diterapkan sebelum halaman tampil"),
    ("Hide anything, for good", "Sembunyikan apa pun, permanen"),
    ("New folder", "Folder baru"),
    ("Import", "Impor"),
    ("Export", "Ekspor"),
    ("Open folder", "Buka folder"),
    ("Clear finished", "Hapus yang selesai"),
    ("Click again to clear", "Klik lagi untuk menghapus"),
    ("Clear matching", "Hapus yang cocok"),
    ("Clear history", "Hapus riwayat"),
    ("Clear cookies & data", "Hapus cookie & data"),
    ("Reset all", "Atur ulang semua"),
    ("Apply", "Terapkan"),
    ("Add extension…", "Tambah ekstensi…"),
    ("Open", "Buka"),
    ("Show again", "Tampilkan lagi"),
    ("Downloading…", "Mengunduh…"),
    ("Done", "Selesai"),
    ("Failed", "Gagal"),
    ("Hidden elements", "Elemen tersembunyi"),
    ("Hidden on every visit to this site", "Disembunyikan di setiap kunjungan ke situs ini"),
    ("Rules added in a private tab last only while that tab is open.", "Aturan yang dibuat di tab privat hanya berlaku selama tab itu terbuka."),
    ("All", "Semua"),
    ("Ad blocking on", "Pemblokiran iklan di"),
    ("Off for this site only.", "Mati hanya untuk situs ini."),
    ("On here, following the setting above.", "Nyala di sini, mengikuti pengaturan di atas."),
    ("PAUSED SITES", "SITUS DIJEDA"),
    ("Resume", "Lanjutkan"),
    ("Pause", "Jeda"),
    ("Paused", "Dijeda"),
    ("Save", "Simpan"),
    ("Remove", "Hapus"),
    ("Today", "Hari ini"),
    ("Yesterday", "Kemarin"),
    ("Earlier", "Lebih awal"),
    ("tags, comma separated", "tag, dipisah koma"),
    ("Remove from list", "Hapus dari daftar"),
    ("All bookmarks", "Semua markah"),
    ("Search bookmarks", "Cari markah"),
    ("Search history", "Cari riwayat"),
    ("Search downloads", "Cari unduhan"),
    ("Nothing matches", "Tidak ada yang cocok"),
    ("Try fewer or different words.", "Coba lebih sedikit atau kata lain."),
    ("No bookmarks yet", "Belum ada markah"),
    ("Press Ctrl+Shift+B on a page you want to come back to.", "Tekan Ctrl+Shift+B di halaman yang ingin kamu buka lagi."),
    ("This folder is empty", "Folder ini kosong"),
    ("Bookmarks and folders you add here show up here.", "Markah dan folder yang kamu tambahkan di sini akan muncul."),
    ("No history yet", "Belum ada riwayat"),
    ("Pages you visit show up here. Private tabs never do.", "Halaman yang kamu kunjungi muncul di sini. Tab privat tidak pernah."),
    ("No downloads yet", "Belum ada unduhan"),
    ("Files you download from a page land in your Downloads folder and appear here.", "File yang kamu unduh dari halaman masuk ke folder Unduhan dan muncul di sini."),
    ("Open a page first", "Buka halaman dulu"),
    ("What is hidden is kept per site, so it appears here once you are on one.", "Yang disembunyikan disimpan per situs, jadi muncul di sini saat kamu membuka situsnya."),
    ("Nothing is hidden here", "Tidak ada yang disembunyikan di sini"),
    ("Press Ctrl+Shift+H on a page, then click the thing you never want to see again.", "Tekan Ctrl+Shift+H di halaman, lalu klik hal yang tidak ingin kamu lihat lagi."),
    // ----- The command palette -----
    ("Reopen closed tab", "Buka lagi tab yang tertutup"),
    ("Pin or unpin tab", "Sematkan atau lepas tab"),
    ("Import bookmarks", "Impor markah"),
    ("Export bookmarks", "Ekspor markah"),
    ("Next workspace", "Ruang kerja berikutnya"),
    ("Theme: Light", "Tema: Terang"),
    ("Theme: Dark", "Tema: Gelap"),
    ("Theme: System", "Tema: Sistem"),
    ("Zoom in", "Perbesar"),
    ("Zoom out", "Perkecil"),
    ("Zoom reset", "Reset zoom"),
    ("Fold the column", "Lipat kolom"),
    ("Copy address", "Salin alamat"),
    ("Install update", "Pasang pembaruan"),
    ("Reload filter lists", "Muat ulang daftar filter"),
    ("Update filter lists", "Perbarui daftar filter"),
    ("Brave's and uBlock's, from the mirror", "Milik Brave dan uBlock, dari mirror"),
    ("Filter lists updated", "Daftar filter diperbarui"),
    ("lists", "daftar"),
    ("Filter lists are already being updated", "Daftar filter sedang diperbarui"),
    ("Downloading filter lists…", "Mengunduh daftar filter…"),
    ("Install extension from link", "Pasang ekstensi dari tautan"),
    ("Update extensions", "Perbarui ekstensi"),
    ("Print page", "Cetak halaman"),
    ("Fullscreen", "Layar penuh"),
    ("Address field", "Kolom alamat"),
    ("Switch tab field", "Kolom pindah tab"),
    ("Reload from origin", "Muat ulang dari asal"),
    ("Prefix key", "Tombol prefix"),
    ("Bookmarks panel", "Panel markah"),
    ("History panel", "Panel riwayat"),
    ("Downloads panel", "Panel unduhan"),
    ("Paste and go", "Tempel dan buka"),
    ("Next tab", "Tab berikutnya"),
    ("Previous tab", "Tab sebelumnya"),
    ("Developer tools", "Alat pengembang"),
    ("press keys…", "tekan tombol…"),
    ("Music view", "Tampilan musik"),
    ("Music card", "Kartu musik"),
    ("Music", "Musik"),
    ("Music card shown", "Kartu musik ditampilkan"),
    ("Music card hidden", "Kartu musik disembunyikan"),
    ("a small player over the page", "pemutar kecil di atas halaman"),
    ("Back to the page", "Kembali ke halaman"),
    ("waiting for sound", "menunggu suara"),
    ("Play or pause", "Putar atau jeda"),
    ("Playback speed", "Kecepatan putar"),
    ("Mute", "Bisukan"),
    ("run page tool", "jalankan tool halaman"),
    ("Current tab", "Tab ini"),
    ("Switch to tab", "Pindah ke tab"),
    ("Open address", "Buka alamat"),
    ("Search with", "Cari dengan"),
    // ----- Toasts -----
    ("Update ready, restarting into the installer…", "Pembaruan siap, memulai ulang ke installer…"),
    ("Update ready, opening the installer…", "Pembaruan siap, membuka installer…"),
    ("Couldn't open the installer", "Gagal membuka installer"),
    ("Update download failed", "Unduhan pembaruan gagal"),
    ("The update is already downloading", "Pembaruan sedang diunduh"),
    ("is ready to install", "siap dipasang"),
    ("No update to install", "Tidak ada pembaruan untuk dipasang"),
    ("Downloading the update…", "Mengunduh pembaruan…"),
    ("No video to float here", "Tidak ada video untuk diapungkan di sini"),
    ("Video back in the page", "Video kembali ke halaman"),
    ("Video floated · Ctrl+Shift+P again to put it back", "Video diapungkan · Ctrl+Shift+P lagi untuk mengembalikan"),
    ("No closed tab to reopen", "Tidak ada tab tertutup untuk dibuka lagi"),
    ("Nothing to copy on a new tab", "Tidak ada yang bisa disalin di tab baru"),
    ("Address copied", "Alamat disalin"),
    ("Clipboard is empty", "Clipboard kosong"),
    ("Couldn't read the clipboard", "Tidak bisa membaca clipboard"),
    ("An extension is already being installed", "Ekstensi sedang dipasang"),
    ("Downloading the extension from the Web Store…", "Mengunduh ekstensi dari Web Store…"),
    ("Network settings applied · pages reload", "Pengaturan jaringan diterapkan · halaman dimuat ulang"),
    ("Extensions are already being updated", "Ekstensi sedang diperbarui"),
    ("No Store extensions to update", "Tidak ada ekstensi Web Store untuk diperbarui"),
    ("Extension removed", "Ekstensi dihapus"),
    ("Find works on a page, not a new tab", "Pencarian bekerja di halaman, bukan tab baru"),
    ("Open a page before hiding something", "Buka halaman dulu sebelum menyembunyikan sesuatu"),
    ("Hidden in this private tab only", "Hanya disembunyikan di tab privat ini"),
    ("Shown again", "Ditampilkan lagi"),
    ("Reading mode works on an open page", "Mode baca bekerja di halaman yang terbuka"),
    ("Reading mode works on web pages", "Mode baca bekerja di halaman web"),
    ("Nothing to bookmark on a new tab", "Tidak ada yang bisa dimarkah di tab baru"),
    ("Only web pages can be bookmarked", "Hanya halaman web yang bisa dimarkah"),
    ("No bookmarks found in that file", "Tidak ada markah di file itu"),
    ("Bookmarks exported", "Markah diekspor"),
    ("Nothing to clear", "Tidak ada yang bisa dihapus"),
    ("History cleared", "Riwayat dihapus"),
    ("Browsing data cleared", "Data penjelajahan dihapus"),
    ("No filter lists in the Filters folder", "Tidak ada daftar filter di folder Filters"),
    ("Nothing to print on a new tab", "Tidak ada yang bisa dicetak di tab baru"),
    ("No video on a new tab", "Tidak ada video di tab baru"),
    ("Open another tab first", "Buka tab lain dulu"),
    ("No more windows", "Tidak bisa membuka jendela lagi"),
    ("Reading mode · Ctrl+Shift+R returns to the page", "Mode baca · Ctrl+Shift+R kembali ke halaman"),
    ("Copy a Chrome Web Store extension link first", "Salin dulu tautan ekstensi Chrome Web Store"),
    ("Checking the Chrome Web Store for extension updates…", "Memeriksa pembaruan ekstensi di Chrome Web Store…"),
    ("That folder isn't an unpacked extension (no usable manifest.json)", "Folder itu bukan ekstensi unpacked (manifest.json tidak bisa dipakai)"),
    ("Added", "Ditambahkan"),
    ("pages reload with it", "halaman dimuat ulang"),
    ("is available", "tersedia"),
    ("Couldn't start the page engine", "Tidak bisa memulai mesin halaman"),
    ("Hidden on", "Disembunyikan di"),
    ("to review", "untuk meninjau"),
    ("Filters reloaded", "Filter dimuat ulang"),
    ("rules", "aturan"),
    ("At most", "Paling banyak"),
    ("panes in a tab", "pane dalam satu tab"),
    ("is already", "sudah dipakai"),
    ("is now", "sekarang"),
    ("Extension wouldn't load", "Ekstensi gagal dimuat"),
    ("Downloading", "Mengunduh"),
    ("Downloaded", "Selesai diunduh"),
    ("Download failed", "Unduhan gagal"),
    ("Couldn't copy the extension", "Tidak bisa menyalin ekstensi"),
    ("Removed", "Dihapus"),
    ("Bookmarked", "Ditandai"),
    ("Couldn't read the file", "Tidak bisa membaca file"),
    ("Imported", "Diimpor"),
    ("bookmarks", "markah"),
    ("Couldn't write the file", "Tidak bisa menulis file"),
    ("Cleared", "Dibersihkan"),
    ("matching pages", "halaman yang cocok"),
    ("from the list", "dari daftar"),
    ("Ad blocking resumed on", "Pemblokiran iklan aktif lagi di"),
    ("Version", "Versi"),
    ("for Windows", "untuk Windows"),
    (
        "A quiet browser with one field, tabs that stay out of the way and nothing that wants your attention. Built in Rust on the WebView2 engine already on this PC, after Office Commun's Search for the Mac. MIT licensed.",
        "Browser tenang dengan satu kolom alamat, tab yang tidak menghalangi, dan tidak ada yang menuntut perhatianmu. Dibangun dengan Rust di atas mesin WebView2 yang sudah ada di PC ini, setelah Search for the Mac dari Office Commun. Lisensi MIT.",
    ),
    ("a blank tab", "tab kosong"),
    ("nothing kept afterwards", "tidak ada yang disimpan setelahnya"),
    ("the one in front", "yang di depan"),
    ("themes, search engine, privacy", "tema, mesin pencari, privasi"),
    ("words on this page", "kata di halaman ini"),
    ("every page you visited", "setiap halaman yang kamu kunjungi"),
    ("files you saved", "file yang kamu simpan"),
    ("shrink it to a tile", "kecilkan jadi kotak"),
    ("load the page again", "muat ulang halaman"),
    ("strip the page to the article", "sisakan artikelnya saja"),
    ("send it to its own little window", "kirim ke jendelanya sendiri"),
    ("click an element to remove it for good", "klik elemen untuk menghapusnya permanen"),
    ("from another browser's HTML file", "dari file HTML browser lain"),
    ("to an HTML file", "ke file HTML"),
    ("a fresh group of tabs", "kelompok tab baru"),
    ("its tabs move next door", "tab-tabnya pindah ke sebelah"),
    ("follow Windows", "mengikuti Windows"),
    ("when one has been found", "saat ada yang ditemukan"),
    ("from the Filters folder", "dari folder Filters"),
    ("a Chrome Web Store link on the clipboard", "tautan Chrome Web Store di clipboard"),
    ("check the Chrome Web Store", "cek Chrome Web Store"),
    // ----- The status line -----
    ("new tab", "tab baru"),
    ("FIELD", "KOLOM"),
    ("FIND", "CARI"),
    ("HIDE", "SEMBUNYI"),
    ("HIDDEN", "TERSEMBUNYI"),
    ("EXTENSIONS", "EKSTENSI"),
    ("HISTORY", "RIWAYAT"),
    ("BOOKMARKS", "MARKAH"),
    ("DOWNLOADS", "UNDUHAN"),
    ("SETTINGS", "PENGATURAN"),
    ("TABS", "TAB"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_is_the_source_and_indonesian_has_an_answer() {
        set_language(Lang::English);
        assert_eq!(tr("New tab"), "New tab");
        set_language(Lang::Indonesian);
        assert_eq!(tr("New tab"), "Tab baru");
        // A phrase with no translation yet stays readable in English.
        assert_eq!(tr("Some phrase not translated yet"), "Some phrase not translated yet");
        set_language(Lang::English);
    }

    #[test]
    fn the_translation_table_is_clean() {
        let mut seen: Vec<&str> = Vec::new();
        for (english, translated) in INDONESIAN {
            assert!(!english.trim().is_empty(), "an empty English phrase");
            assert!(!translated.trim().is_empty(), "{} has no Indonesian", english);
            assert!(!seen.contains(english), "{} appears twice", english);
            seen.push(english);
        }
    }
}
