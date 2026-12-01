# SaveVault

Десктопный менеджер игровых сохранений и конфигураций для Windows на базе Tauri v2, Rust, React, TypeScript и Tailwind CSS.

## Возможности

- **Автопоиск игр:** загрузка и локальное кэширование манифеста Ludusavi, резолвинг Windows-плейсхолдеров, чтение реестра и библиотек Steam (`libraryfolders.vdf`, `appmanifest_*.acf`, `userdata`), поиск сохранений Steam-эмуляторов (`RUNE`, `CODEX`, `Goldberg`, `OnlineFix` и др.), а также эвристический поиск в `Documents/My Games`, `Saved Games` и `AppData/LocalLow`.
- **Версионирование и откат:** расчет SHA-256 хешей файлов, упаковка в `.zip` только при наличии изменений, теги и заметки, безопасное восстановление с проверкой контрольных сумм и обязательным предварительным бэкапом текущего состояния (`pre-restore`).
- **Фоновый мониторинг:** отслеживание изменений отслеживаемых папок через `notify` с debounce 5 секунд и автоматическим созданием снапшотов.
- **Редактор конфигов:** поиск, валидация синтаксиса (`JSON`, `INI`, `TOML`, `XML`, `CFG`) и сохранение текстовых конфигураций с обязательным автоматическим бэкапом перед записью (`pre-config`).
- **Кастомные профили:** ручное добавление игр и управление отдельными папками и файлами в профиле.

## Запуск и сборка

Требования: Node.js, Rust (`cargo`), Visual Studio C++ Build Tools (MSVC).

```powershell
npm install
npm run tauri dev
```

Сборка релизной версии:

```powershell
npm run tauri build
```

Проверка бэкенда и тестов:

```powershell
cargo check --manifest-path src-tauri/Cargo.toml
cargo test --lib --manifest-path src-tauri/Cargo.toml
```
