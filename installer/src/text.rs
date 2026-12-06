//! The installer's and uninstaller's words, in English and Spanish.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    Es,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Es => "es",
        }
    }
    pub fn from_code(s: &str) -> Option<Lang> {
        match s.get(..2).map(|p| p.to_ascii_lowercase()).as_deref() {
            Some("en") => Some(Lang::En),
            Some("es") => Some(Lang::Es),
            _ => None,
        }
    }
}

/// (key, English, Spanish)
const TEXT: &[(&str, &str, &str)] = &[
    ("window.setup", "Downloader Pro Setup", "Instalación de Downloader Pro"),
    ("window.uninstall", "Uninstall Downloader Pro", "Desinstalar Downloader Pro"),
    ("step.language", "Language", "Idioma"),
    ("step.welcome", "Welcome", "Bienvenida"),
    ("step.options", "Options", "Opciones"),
    ("step.install", "Installing", "Instalación"),
    ("step.done", "Finished", "Listo"),
    ("lang.title", "Choose your language / Elige tu idioma", "Choose your language / Elige tu idioma"),
    ("lang.body", "Downloader Pro will use this language. You can change it later in Settings.", "Downloader Pro usará este idioma. Puedes cambiarlo después en Configuración."),
    ("lang.kept", "Your current language setting in Downloader Pro is kept.", "Se mantiene el idioma que ya tienes en Downloader Pro."),
    ("common.continue", "Continue", "Continuar"),
    ("common.back", "Back", "Atrás"),
    ("common.next", "Next", "Siguiente"),
    ("common.cancel", "Cancel", "Cancelar"),
    ("common.close", "Close", "Cerrar"),
    ("common.retry", "Try again", "Reintentar"),
    ("welcome.title", "Welcome to Downloader Pro", "Te damos la bienvenida a Downloader Pro"),
    ("welcome.body", "A download manager with several connections per file, categories, a queue with a scheduler, a speed limit and a browser extension.", "Un gestor de descargas con varias conexiones por archivo, categorías, cola con programador, límite de velocidad y extensión para el navegador."),
    ("welcome.version", "Version {v}", "Versión {v}"),
    ("welcome.upgrade", "Downloader Pro {old} is installed. It will be updated to {new}; your downloads and settings are kept.", "Downloader Pro {old} está instalado. Se actualizará a la versión {new}; tus descargas y tu configuración se conservan."),
    ("welcome.same", "This version is already installed. Setup will repair it; your downloads and settings are kept.", "Esta versión ya está instalada. La instalación la reparará; tus descargas y tu configuración se conservan."),
    ("welcome.per_user", "It is installed for your Windows account only, so administrator rights aren’t needed.", "Se instala solo para tu cuenta de Windows, así que no hacen falta permisos de administrador."),
    ("welcome.unsigned", "This installer isn’t digitally signed, so Windows may show a warning when you run it.", "Este instalador no está firmado digitalmente, así que Windows puede mostrar un aviso al ejecutarlo."),
    ("options.title", "Installation options", "Opciones de instalación"),
    ("options.folder", "Install in", "Instalar en"),
    ("options.browse", "Browse…", "Examinar…"),
    ("options.space", "Space needed: {size}", "Espacio necesario: {size}"),
    ("options.desktop", "Create a desktop shortcut", "Crear un acceso directo en el escritorio"),
    ("options.start_menu", "Add to the Start menu", "Añadir al menú Inicio"),
    ("options.launch", "Open Downloader Pro when setup finishes", "Abrir Downloader Pro al terminar"),
    ("options.autostart", "Start Downloader Pro with Windows (in the background)", "Iniciar Downloader Pro con Windows (en segundo plano)"),
    ("options.autostart_hint", "Waits in the notification area for your browser’s downloads.", "Espera en el área de notificación las descargas del navegador."),
    ("options.browser", "Prepare the browser extension", "Preparar la extensión del navegador"),
    ("options.browser_hint", "Copies the Chrome/Edge extension to a folder. You add it to your browser yourself (“Load unpacked”); nothing is installed in the browser without you.", "Copia la extensión para Chrome/Edge a una carpeta. Tú la añades al navegador («Cargar descomprimida»); no se instala nada en el navegador sin ti."),
    ("options.install", "Install", "Instalar"),
    ("options.update", "Update", "Actualizar"),
    ("options.bad_folder", "Choose a folder on this computer (a full path such as C:\\Users\\…).", "Elige una carpeta de este equipo (una ruta completa como C:\\Users\\…)."),
    ("progress.title", "Installing Downloader Pro", "Instalando Downloader Pro"),
    ("progress.title_uninstall", "Removing Downloader Pro", "Quitando Downloader Pro"),
    ("progress.check", "Closing Downloader Pro if it’s open", "Cerrando Downloader Pro si está abierto"),
    ("progress.autostart", "Setting up start with Windows", "Configurando el inicio con Windows"),
    ("progress.copy", "Copying the program", "Copiando el programa"),
    ("progress.uninstaller", "Adding the uninstaller", "Añadiendo el desinstalador"),
    ("progress.settings", "Saving your language", "Guardando tu idioma"),
    ("progress.shortcuts", "Creating shortcuts", "Creando accesos directos"),
    ("progress.register", "Registering in Windows", "Registrando en Windows"),
    ("progress.extension", "Preparing the browser extension", "Preparando la extensión del navegador"),
    ("progress.cleanup", "Finishing", "Terminando"),
    ("progress.rollback", "Undoing the changes…", "Deshaciendo los cambios…"),
    ("progress.remove_files", "Removing the program", "Quitando el programa"),
    ("progress.remove_shortcuts", "Removing shortcuts", "Quitando los accesos directos"),
    ("progress.remove_registry", "Removing the Windows registration", "Quitando el registro de Windows"),
    ("progress.remove_data", "Deleting all of Downloader Pro’s data", "Borrando todos los datos de Downloader Pro"),
    ("error.running", "Downloader Pro is open and didn’t close. Quit it from its icon in the notification area (right-click › Quit) and try again.", "Downloader Pro está abierto y no se cerró. Ciérralo desde su icono del área de notificación (clic derecho › Salir) y vuelve a intentarlo."),
    ("error.no_payload", "This installer was built without the program inside. Build the app in release mode and the installer again.", "Este instalador se compiló sin el programa dentro. Compila la aplicación en modo release y después el instalador."),
    ("error.permission", "Setup can’t write to this folder. Choose a folder inside your user profile.", "La instalación no puede escribir en esta carpeta. Elige una carpeta dentro de tu perfil de usuario."),
    ("done.title", "Downloader Pro is ready", "Downloader Pro está listo"),
    ("done.body", "Setup finished successfully.", "La instalación terminó correctamente."),
    ("done.browser", "To connect your browser, open the extension folder, then in chrome://extensions (or edge://extensions) turn on Developer mode, click “Load unpacked” and choose that folder.", "Para conectar el navegador, abre la carpeta de la extensión; después, en chrome://extensions (o edge://extensions), activa el Modo de desarrollador, pulsa «Cargar descomprimida» y elige esa carpeta."),
    ("done.open_extension", "Open extension folder", "Abrir carpeta de la extensión"),
    ("done.finish", "Finish", "Finalizar"),
    ("failed.title", "Setup couldn’t finish", "La instalación no pudo terminar"),
    ("failed.rolled_back", "Your computer was left as it was before.", "Tu equipo ha quedado como estaba antes."),
    ("failed.details", "Details", "Detalles"),
    ("cancelled.title", "Setup was cancelled", "Se canceló la instalación"),
    ("uninstall.title", "Uninstall Downloader Pro", "Desinstalar Downloader Pro"),
    ("uninstall.body", "Downloader Pro will be removed from this computer. Files you downloaded are never deleted.", "Downloader Pro se quitará de este equipo. Los archivos que descargaste nunca se borran."),
    ("uninstall.keep_data", "Delete all of Downloader Pro’s data too: download list, settings, YouTube components, unfinished downloads and the browser extension folder", "Borrar también todos los datos de Downloader Pro: lista de descargas, configuración, componentes de YouTube, descargas sin terminar y la carpeta de la extensión"),
    ("uninstall.kept_files", "Files you downloaded completely are always kept.", "Los archivos que descargaste por completo se conservan siempre."),
    ("uninstall.confirm", "Uninstall", "Desinstalar"),
    ("uninstall.done", "Downloader Pro was removed", "Se quitó Downloader Pro"),
    ("uninstall.done_body", "Thanks for using it. If you added the browser extension, remove it from your browser’s extensions page.", "Gracias por usarlo. Si añadiste la extensión del navegador, quítala desde la página de extensiones del navegador."),
    ("uninstall.not_found", "Downloader Pro doesn’t seem to be installed.", "Parece que Downloader Pro no está instalado."),
    ("uninstall.failed", "Some parts couldn’t be removed", "No se pudieron quitar algunas partes"),
    ("shortcut.description", "Download manager", "Gestor de descargas"),
];

pub fn t(lang: Lang, key: &str) -> &'static str {
    TEXT.iter()
        .find(|(k, _, _)| *k == key)
        .map(|(_, en, es)| if lang == Lang::Es { *es } else { *en })
        .unwrap_or("")
}

pub fn tf(lang: Lang, key: &str, args: &[(&str, &str)]) -> String {
    let mut s = t(lang, key).to_string();
    for (k, v) in args {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

pub fn fmt_size(lang: Lang, bytes: u64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    let s = format!("{mb:.1}");
    let s = if lang == Lang::Es { s.replace('.', ",") } else { s };
    format!("{s} MB")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_has_both_languages_and_matching_placeholders() {
        let mut seen = std::collections::HashSet::new();
        for (k, en, es) in TEXT {
            assert!(seen.insert(*k), "duplicate key {k}");
            assert!(!en.is_empty() && !es.is_empty(), "{k}");
            let ph = |s: &str| s.matches('{').count();
            assert_eq!(ph(en), ph(es), "{k}");
        }
    }

    #[test]
    fn every_key_used_in_the_code_exists() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        for entry in std::fs::read_dir(dir).unwrap() {
            let src = std::fs::read_to_string(entry.unwrap().path()).unwrap();
            for pat in ["t(lang, \"", "tf(lang, \"", "tx(\""] {
                let mut rest = src.as_str();
                while let Some(i) = rest.find(pat) {
                    let after = &rest[i + pat.len()..];
                    let end = after.find('"').unwrap();
                    let key = &after[..end];
                    if key.contains('.') && !key.contains(' ') {
                        assert!(TEXT.iter().any(|(k, _, _)| *k == key), "missing text: {key}");
                    }
                    rest = &after[end..];
                }
            }
        }
    }

    #[test]
    fn language_codes() {
        assert_eq!(Lang::from_code("es-MX"), Some(Lang::Es));
        assert_eq!(Lang::from_code("EN"), Some(Lang::En));
        assert_eq!(Lang::from_code("fr"), None);
    }
}
