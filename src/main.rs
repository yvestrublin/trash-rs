use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TrashItem {
    name: String,
    original_path: String,
    deletion_date: String,
    trash_path: PathBuf,
}

struct TrashManager {
    trash_info_dir: PathBuf,
    trash_files_dir: PathBuf,
}

impl TrashManager {
    fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let home = std::env::var("HOME")?;
        let trash_dir = PathBuf::from(format!("{}/.local/share/Trash", home));
        let trash_info_dir = trash_dir.join("info");
        let trash_files_dir = trash_dir.join("files");

        Ok(TrashManager {
            trash_info_dir,
            trash_files_dir,
        })
    }

    fn get_trash_items(&self) -> Result<Vec<TrashItem>, Box<dyn std::error::Error>> {
        let mut items = Vec::new();

        if !self.trash_info_dir.exists() {
            return Ok(items);
        }

        for entry in fs::read_dir(&self.trash_info_dir)? {
            let entry = entry?;
            let path = entry.path();

            if path.extension().and_then(|s| s.to_str()) == Some("trashinfo") {
                if let Some(item) = self.parse_trashinfo(&path)? {
                    items.push(item);
                }
            }
        }

        items.sort_by(|a, b| b.deletion_date.cmp(&a.deletion_date));
        Ok(items)
    }

    fn parse_trashinfo(
        &self,
        path: &Path,
    ) -> Result<Option<TrashItem>, Box<dyn std::error::Error>> {
        let content = fs::read_to_string(path)?;
        let mut original_path = String::new();
        let mut deletion_date = String::new();

        for line in content.lines() {
            if line.starts_with("Path=") {
                original_path = line[5..].to_string();
                // Décoder l'URL encoding
                original_path = urlencoding::decode(&original_path)?.into_owned();
            } else if line.starts_with("DeletionDate=") {
                deletion_date = line[13..].to_string();
            }
        }

        if original_path.is_empty() {
            return Ok(None);
        }

        let file_name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Unknown")
            .to_string();

        let trash_path = self.trash_files_dir.join(&file_name);
        let name = Path::new(&original_path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&file_name)
            .to_string();

        Ok(Some(TrashItem {
            name,
            original_path,
            deletion_date,
            trash_path,
        }))
    }

    fn restore_items(
        &self,
        items: &[TrashItem],
    ) -> Result<Vec<String>, Box<dyn std::error::Error>> {
        let mut restored = Vec::new();
        let mut errors = Vec::new();

        for item in items {
            match self.restore_item(item) {
                Ok(_) => restored.push(item.name.clone()),
                Err(e) => errors.push(format!("{}: {}", item.name, e)),
            }
        }

        if !errors.is_empty() {
            return Err(format!("Erreurs lors de la restauration:\n{}", errors.join("\n")).into());
        }

        Ok(restored)
    }

    fn restore_item(&self, item: &TrashItem) -> Result<(), Box<dyn std::error::Error>> {
        let dest = Path::new(&item.original_path);

        // Vérifier si le fichier source existe
        if !item.trash_path.exists() {
            return Err(format!("Le fichier source n'existe pas: {:?}", item.trash_path).into());
        }

        // Créer les dossiers parents si nécessaire
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }

        // Déplacer le fichier
        fs::rename(&item.trash_path, dest)?;

        // Supprimer le fichier .trashinfo
        let info_file = self.trash_info_dir.join(format!(
            "{}.trashinfo",
            item.trash_path.file_name().unwrap().to_str().unwrap()
        ));
        if info_file.exists() {
            fs::remove_file(info_file)?;
        }

        Ok(())
    }

    fn count_items(&self) -> usize {
        self.get_trash_items().map(|items| items.len()).unwrap_or(0)
    }

    fn empty_trash(&self) -> Result<usize, Box<dyn std::error::Error>> {
        let mut count = 0;

        // Supprimer tous les fichiers
        if self.trash_files_dir.exists() {
            for entry in fs::read_dir(&self.trash_files_dir)? {
                let entry = entry?;
                let path = entry.path();

                if path.is_dir() {
                    fs::remove_dir_all(&path)?;
                } else {
                    fs::remove_file(&path)?;
                }
                count += 1;
            }
        }

        // Supprimer tous les fichiers .trashinfo
        if self.trash_info_dir.exists() {
            for entry in fs::read_dir(&self.trash_info_dir)? {
                let entry = entry?;
                let path = entry.path();

                if path.extension().and_then(|s| s.to_str()) == Some("trashinfo") {
                    fs::remove_file(&path)?;
                }
            }
        }

        Ok(count)
    }
}

fn show_gui(items: Vec<TrashItem>) -> Result<Vec<TrashItem>, Box<dyn std::error::Error>> {
    if items.is_empty() {
        Command::new("yad")
            .args(&[
                "--info",
                "--title=Corbeille",
                "--text=La corbeille est vide",
                "--button=OK:0",
            ])
            .status()?;
        return Ok(Vec::new());
    }

    // Créer un index pour retrouver les items
    let indexed_items: Vec<(usize, &TrashItem)> = items.iter().enumerate().collect();

    // Construire tous les arguments en une seule liste
    let mut all_args = vec![
        "--list".to_string(),
        "--title=Gestionnaire de Corbeille".to_string(),
        "--text=Sélectionnez les fichiers à restaurer".to_string(),
        "--checklist".to_string(),
        "--column=Restaurer".to_string(),
        "--column=Index".to_string(),
        "--column=Nom".to_string(),
        "--column=Chemin original".to_string(),
        "--column=Date de suppression".to_string(),
        "--width=800".to_string(),
        "--height=600".to_string(),
        "--button=Annuler:1".to_string(),
        "--button=Restaurer:0".to_string(),
        "--search-column=3".to_string(),
        "--print-column=2".to_string(),
        "--hide-column=2".to_string(),
    ];

    for (idx, item) in indexed_items.iter() {
        all_args.push("FALSE".to_string());
        all_args.push(idx.to_string());
        all_args.push(item.name.clone());
        all_args.push(item.original_path.clone());
        all_args.push(item.deletion_date.clone());
    }

    let output = Command::new("yad").args(&all_args).output()?;

    if !output.status.success() {
        return Ok(Vec::new());
    }

    let result = String::from_utf8_lossy(&output.stdout);
    let mut selected_items = Vec::new();

    for line in result.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }

        // Parser chaque partie séparée par |
        for part in line.split('|') {
            let part = part.trim();
            if let Ok(idx) = part.parse::<usize>() {
                if idx < items.len() {
                    selected_items.push(items[idx].clone());
                    break; // On a trouvé l'index, pas besoin de continuer
                }
            }
        }
    }

    Ok(selected_items)
}

fn confirm_restore(items: &[TrashItem]) -> Result<bool, Box<dyn std::error::Error>> {
    let text = format!(
        "Voulez-vous vraiment restaurer {} élément(s) ?\n\n{}",
        items.len(),
        items
            .iter()
            .take(10)
            .map(|i| format!("• {}", i.name))
            .collect::<Vec<_>>()
            .join("\n")
            + if items.len() > 10 { "\n..." } else { "" }
    );

    let output = Command::new("yad")
        .args(&[
            "--question",
            "--title=Confirmation",
            &format!("--text={}", text),
            "--button=Annuler:1",
            "--button=Restaurer:0",
        ])
        .status()?;

    Ok(output.success())
}

fn show_success(count: usize) -> Result<(), Box<dyn std::error::Error>> {
    Command::new("yad")
        .args(&[
            "--info",
            "--title=Succès",
            &format!("--text={} élément(s) restauré(s) avec succès !", count),
            "--button=OK:0",
        ])
        .status()?;
    Ok(())
}

fn confirm_empty_trash(count: usize) -> Result<bool, Box<dyn std::error::Error>> {
    let text = format!(
        "⚠️ Attention : Cette action est irréversible !\n\nVoulez-vous vraiment vider la corbeille et supprimer définitivement {} élément(s) ?",
        count
    );

    let output = Command::new("yad")
        .args(&[
            "--question",
            "--title=Vider la corbeille",
            &format!("--text={}", text),
            "--button=Annuler:1",
            "--button=Vider:0",
            "--image=dialog-warning",
        ])
        .status()?;

    Ok(output.success())
}

fn show_empty_success(count: usize) -> Result<(), Box<dyn std::error::Error>> {
    Command::new("yad")
        .args(&[
            "--info",
            "--title=Corbeille vidée",
            &format!("--text={} élément(s) supprimé(s) définitivement.", count),
            "--button=OK:0",
        ])
        .status()?;
    Ok(())
}

fn show_error(error: &str) -> Result<(), Box<dyn std::error::Error>> {
    Command::new("yad")
        .args(&[
            "--error",
            "--title=Erreur",
            &format!("--text={}", error),
            "--button=OK:0",
        ])
        .status()?;
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let manager = TrashManager::new()?;

    // Vérifier d'abord si on a un argument
    let mode = if args.len() > 1 {
        args[1].as_str()
    } else {
        "status"
    };

    match mode {
        "gui" => {
            // Mode GUI: ouvrir l'interface de restauration
            let items = manager.get_trash_items()?;
            let selected = show_gui(items)?;

            if !selected.is_empty() {
                if confirm_restore(&selected)? {
                    match manager.restore_items(&selected) {
                        Ok(restored) => {
                            show_success(restored.len())?;
                        }
                        Err(e) => {
                            show_error(&e.to_string())?;
                        }
                    }
                }
            }
        }
        "empty" => {
            // Mode vider la corbeille
            let count = manager.count_items();

            if count == 0 {
                Command::new("yad")
                    .args(&[
                        "--info",
                        "--title=Corbeille",
                        "--text=La corbeille est déjà vide.",
                        "--button=OK:0",
                    ])
                    .status()?;
            } else if confirm_empty_trash(count)? {
                match manager.empty_trash() {
                    Ok(deleted) => {
                        show_empty_success(deleted)?;
                    }
                    Err(e) => {
                        show_error(&format!("Erreur lors du vidage : {}", e))?;
                    }
                }
            }
        }
        _ => {
            // Mode i3status: afficher le nombre d'éléments
            // let count = manager.count_items();
            // let icon = if count > 0 { "" } else { "" };
            // let icon = "\u{f1f8}";

            println!(
                // r#"{{"text": "{} {}", "state": "{}", "instance": "trash"}}"#,
                r#"{{"text": "{}", "state": "idle", "instance": "trash"}}"#,
                " \u{f1f8} "
            );
        }
    }

    Ok(())
}
