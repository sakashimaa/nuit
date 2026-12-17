# Nuit

Нативный редактор кода для Windows с управлением с клавиатуры и Vim по умолчанию.

## Запуск в Windows

Нужны Rust stable с целью `x86_64-pc-windows-msvc`, Visual Studio 2022
или Build Tools с компонентами «Разработка классических приложений на C++»
и Windows SDK (включая `fxc.exe` для шейдеров Direct3D).

В PowerShell из корня проекта выполните

```powershell
cargo run --locked
```

Первая сборка может занять несколько минут. Cargo сам скачает недостающие
зависимости по `Cargo.lock`. Если после установки Rust команда `cargo` не
найдена, откройте новый PowerShell или добавьте Cargo в текущую сессию

```powershell
$env:Path = "$HOME\.cargo\bin;$env:Path"
```

| Команда                              | Действие                                            |
| ------------------------------------ | --------------------------------------------------- |
| `cargo check --locked --all-targets` | Проверить компиляцию редактора и тестов без запуска |
| `cargo test --locked`                | Запустить тесты обработки клавиш                    |
| `cargo fmt --all -- --check`         | Проверить форматирование Rust                       |
| `cargo run --locked --release`       | Собрать и запустить оптимизированную версию         |
| `cargo build --locked --release`     | Собрать `target\release\nuit.exe` без запуска       |

## Клавиатура

Реализован базовый набор команд Vim. Стартовый режим — **Normal**.
Буквенные команды работают на тех же клавишах в раскладках QWERTY и ЙЦУКЕН.
В **Normal** курсор выглядит как голубой блок, в **Visual** — как фиолетовый.
В **Insert** видна тонкая вертикальная каретка.

Во всех режимах по умолчанию включена относительная нумерация строк.
Текущая строка показывает свой номер в файле, остальные — расстояние до неё
в шагах `j` или `k`. Свёрнутый блок считается одной строкой.

| Клавиши                      | Действие                                                        |
| ---------------------------- | --------------------------------------------------------------- |
| `h` `j` `k` `l` или стрелки  | Влево, вниз, вверх, вправо                                      |
| `0` / `$` или `Home` / `End` | Начало / конец строки                                           |
| `gg` / `G`                   | Начало первой / последней строки                                |
| `i` / `a` / `A`              | Перейти в **Insert** у курсора / после символа / в конце строки |
| `v`                          | Включить **Visual** или снять выделение                          |
| `y` / `Ctrl+C`               | Скопировать выделение в **Visual** и вернуться в **Normal**     |
| `Esc`                        | Вернуться в **Normal** или отменить начатую команду `g`         |
| `u` / `Ctrl+R`               | Отменить / повторить изменение                                  |
| `Alt+F4`                     | Закрыть окно                                                    |

Для проверки нажмите `gg`, затем `v` и трижды `l`. Выделится слово `type`
в первой строке. Нажмите `y`, затем `G`, `A` и `Ctrl+V`, чтобы вставить
его в конце последней строки. Нажмите `Esc` и `u` для отмены правки.

## Структура

- `src/main.rs` — инициализация GPUI Kit и окно приложения.
- `src/workspace.rs` — GPUI Kit Editor, фокус, перехват клавиш и строка состояния.
- `src/vim.rs` — переключение режимов, разбор команд и модульные тесты.
- `src/cursor.rs` — блочный курсор и границы выделения в Visual.
- `assets/nuit.ico` — иконка окна и EXE. Cargo встраивает её через `build.rs` и `assets/nuit.rc`.
- `src/scratch.ts` — встроенный пример, который копируется в буфер при запуске.

## Стек и планы

- Rust, edition 2024
- Cargo Build
- GPUI
- UI-components GPUI Kit
- Windows rendering via Direct3D GPUI
- Text editor GPUI Kit Editor
- Syntax highlighting using Tree-sitter
- Vim self-wrote
- IntelliSense typescript-language-server
- LSP + JSON-RPC
- Fuzzy search nucleo
- ripgrep
- ignore (file traverse)
- file changes using notify
- Git CLI
- Prettier
- ESLint
- serde + TOML for configuration
- tracing for logging
- anyhow + thiserror for error handling
- clap for CLI
