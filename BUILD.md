# Сборка для Windows x64 / Building for Windows x64

**Русский.** Для запуска программы достаточно [готового EXE](https://github.com/AlexBr1972/WinterMagicDesktop/releases/latest/download/WinterMagicDesktop.exe). Для самостоятельной сборки установите Rust с Cargo для Windows x64 и компоновщик для выбранного набора инструментов. Например, для MSVC нужны Visual Studio Build Tools с компонентами разработки на C++ и Windows SDK. Первый запуск Cargo загружает зависимости. Все изображения для сборки уже есть в `assets`.

**English.** To use the app, [download the EXE](https://github.com/AlexBr1972/WinterMagicDesktop/releases/latest/download/WinterMagicDesktop.exe). To build it yourself, install Rust and Cargo for Windows x64 and a linker for your toolchain. For example, MSVC requires Visual Studio Build Tools with the C++ desktop workload and Windows SDK. Cargo downloads dependencies on the first build. The `assets` folder contains all required artwork.

В корневой папке проекта / From the project root:

```powershell
cargo build --release --locked
cargo test --release --locked --all-targets
```

Готовый файл / Output: `target\release\WinterMagicDesktop.exe`

[Условия использования / Terms of use](LICENSE.txt) · [Сторонние компоненты / Third-party notices](THIRD-PARTY-NOTICES.txt)
