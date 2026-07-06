use crate::ast::SystemBlueprint;
use crate::lexer::Lexer;
use crate::parser::Parser;

use std::fs;

pub fn load_blueprint_from_scripts(scripts_dir: &str) -> SystemBlueprint {
    let mut blueprint = SystemBlueprint::new();

    println!("========================================");
    println!(" 🚀 Building Boxy Architecture...");
    println!(" 📁 Target Directory: {}", scripts_dir);
    println!("========================================");

    if let Ok(entries) = fs::read_dir(scripts_dir) {
        let mut loaded_files = 0;

        for entry in entries.flatten() {
            let path = entry.path();

            if path.extension().and_then(|s| s.to_str()) != Some("boxy") {
                continue;
            }

            // ★ 変更: ファイル名（拡張子なし）を取得しておく
            let file_stem = match path.file_stem().and_then(|s| s.to_str()) {
                Some(stem) => stem.to_string(),
                None => continue,
            };

            if let Ok(code) = fs::read_to_string(&path) {
                println!(" 📄 Loading: {}", path.display());

                let mut parser = Parser::new(Lexer::new(&code).tokenize());

                // パース用の一時的なシステム設計図を用意
                let mut file_blueprint = SystemBlueprint::new();

                if let Err(e) = parser.parse_into(&mut file_blueprint) {
                    println!(" ❌ [Parse Error] {}: {}", path.display(), e);
                    continue;
                }

                // ★ バリデーション: 定義されたクラス名とファイル名が一致しているか検証
                let mut is_valid = true;
                for class_name in file_blueprint.classes.keys() {
                    if *class_name != file_stem {
                        println!(
                            " ❌ [Naming Error] ファイル名 '{}' とクラス名 '{}' が一致しません。",
                            file_stem, class_name
                        );
                        is_valid = false;
                    }
                }

                if is_valid {
                    // 問題なければ全体のブループリントにマージする
                    blueprint.classes.extend(file_blueprint.classes);
                    blueprint.states.extend(file_blueprint.states);
                    
                    // 📌 修正: 依存関係（dependencies）やその他の構造もマージするように追加
                    blueprint.dependencies.extend(file_blueprint.dependencies);
                    blueprint.structs.extend(file_blueprint.structs);
                    blueprint.global_functions.extend(file_blueprint.global_functions);
                    
                    loaded_files += 1;
                }
            }
        }

        if loaded_files == 0 {
            println!(" ⚠️ 有効な .boxy ファイルが見つかりませんでした。");
        } else {
            println!(" ✅ {} file(s) loaded successfully.", loaded_files);
        }
    } else {
        println!(
            " ⚠️ '{}' フォルダが存在しないかアクセスできません。",
            scripts_dir
        );
    }

    blueprint
}