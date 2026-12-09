//! Dynamic Atrio's change history, in Spanish, for the person who uses it:
//! Settings > Acerca de > Historial de cambios, and the "Actualizado a"
//! notice once after an update.
//!
//! Every PR that changes what the island does bumps the workspace version
//! (`Cargo.toml`, and each crate in `Cargo.lock`): a fix or small tweak the
//! patch (0.4.0 → 0.4.1), a new feature the minor (→ 0.5.0), and adds its
//! entry on top here. Short plain sentences, no emojis, no code names. The
//! test below fails when the version and the first entry disagree.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Nuevo,
    Mejora,
    Arreglo,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Nuevo => "Nuevo",
            Kind::Mejora => "Mejora",
            Kind::Arreglo => "Arreglo",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Release {
    pub version: &'static str,
    /// The day it came out, YYYY-MM-DD.
    pub date: &'static str,
    pub changes: &'static [(Kind, &'static str)],
}

use Kind::*;

pub const CHANGELOG: &[Release] = &[
    Release {
        version: "0.14.0",
        date: "2026-12-06",
        changes: &[
            (Nuevo, "Apagar desde Atrio: apaga, reinicia o bloquea la PC desde tu teléfono con tu huella."),
            (Nuevo, "Atrio sabe al momento que la PC encendió y te avisa, aunque esté bloqueada."),
            (Mejora, "Se activa en Ajustes > General > Encender la PC."),
        ],
    },
    Release {
        version: "0.13.0",
        date: "2026-12-05",
        changes: &[
            (Nuevo, "PhoneBox: el teléfono de tu escritorio muestra el render, tus tareas, tus horas y la próxima publicación."),
            (Nuevo, "Los avisos del render y de Atrio también llegan al teléfono; los urgentes encienden su pantalla."),
            (Nuevo, "Botones del teléfono que abren Render, Tareas, una nota rápida o el Enfoque en la isla."),
            (Mejora, "Se activa en Ajustes > General > Teléfono."),
            (Nuevo, "Encender la PC desde Atrio: al prender, la isla avisa a Atrio que la PC ya está encendida."),
            (Nuevo, "Bloquear al encender: si Windows entra solo, la isla bloquea la pantalla al iniciar."),
        ],
    },
    Release {
        version: "0.12.1",
        date: "2026-12-05",
        changes: &[
            (Mejora, "La barrita guía sale de la isla al ocultarse, se estira bajo el puntero y vuelve a ser la isla al abrirla."),
            (Mejora, "La barrita se atenúa sola y cambia un poco de lugar cada vez, para cuidar las pantallas OLED."),
        ],
    },
    Release {
        version: "0.12.0",
        date: "2026-12-05",
        changes: &[
            (Nuevo, "La isla se actualiza sola: revisa Atrio cada hora, descarga la versión nueva y te pregunta cuándo instalarla."),
            (Nuevo, "Menú de la isla > Buscar actualizaciones, para revisar en el momento."),
        ],
    },
    Release {
        version: "0.11.1",
        date: "2026-12-04",
        changes: &[(Mejora, "Con el estilo Oculta, una barrita delgada arriba marca dónde está la isla. Se quita en Ajustes > Apariencia.")],
    },
    Release {
        version: "0.11.0",
        date: "2026-12-04",
        changes: &[
            (Nuevo, "Un solo instalador: trae también los avisos de Windows (WhatsApp, Telegram). Windows pide permiso una vez."),
            (Nuevo, "El instalador que descargas en Atrio, en Ajustes > Conexiones, abre la isla ya conectada a tu cuenta."),
        ],
    },
    Release {
        version: "0.10.0",
        date: "2026-12-04",
        changes: &[
            (Nuevo, "Archivos: pasa el cursor sobre una imagen o un video y súbelo a la Biblioteca de Atrio con un clic."),
            (Nuevo, "La tarjeta muestra cómo va la subida, y al terminar un aviso abre la Biblioteca."),
        ],
    },
    Release {
        version: "0.9.0",
        date: "2026-12-04",
        changes: &[
            (Nuevo, "Avisos de Windows en la isla: WhatsApp, Telegram y las demás apps, en tu PC y sin mandarlos a ningún lado."),
            (Nuevo, "Se activan una vez con activar-avisos, que deja la isla en su carpeta y le da el permiso que Windows pide."),
            (Mejora, "Al desinstalar la isla también se quita ese permiso."),
        ],
    },
    Release {
        version: "0.8.0",
        date: "2026-12-04",
        changes: &[
            (Nuevo, "Monitor de 3ds Max: la isla cerrada muestra el render en curso, sus frames y cuánto falta."),
            (Nuevo, "La página Render enseña la vista previa del último frame, la cámara, el promedio por frame y el tiempo restante."),
            (Nuevo, "Aviso cuando un render termina, parece detenido, va lento o 3ds Max se cierra; también llega al teléfono."),
            (Nuevo, "Tus horas en 3ds Max se cuentan solo mientras trabajas en el visor y pasan a Atrio por escena y proyecto."),
            (Nuevo, "Ajustes > General > 3ds Max instala el script en 3ds Max con un botón."),
            (Nuevo, "Modo render: la PC no se suspende mientras 3ds Max renderiza."),
            (Nuevo, "Si el disco del render o F: tiene menos de 20 GB libres al empezar, la isla te avisa."),
        ],
    },
    Release {
        version: "0.7.0",
        date: "2026-12-04",
        changes: &[
            (Nuevo, "Los avisos de Atrio traen su botón: Hecha en un recordatorio de tarea, Posponer en uno de nota."),
            (Nuevo, "Un post que falló se reintenta desde el aviso, y un comentario nuevo se responde desde la isla."),
            (Nuevo, "En los últimos 15 minutos antes de un post programado, la isla cerrada cuenta los minutos."),
            (Nuevo, "Ctrl+Alt+N abre una nota rápida para Atrio desde cualquier app."),
        ],
    },
    Release {
        version: "0.6.0",
        date: "2026-12-04",
        changes: &[
            (Nuevo, "La página Tareas muestra tus tareas de hoy en Atrio: las atrasadas, las de hoy con su hora y las sin fecha."),
            (Nuevo, "Palomea una tarea en la isla y queda hecha en Atrio; las que escribes ahí se guardan para hoy."),
            (Nuevo, "Nota rápida: el botón Nota de Tareas guarda lo que escribes en Notas de Atrio."),
            (Mejora, "Ajustes > General junta Avisos de Atrio y el nuevo Tareas de Atrio en su propio grupo."),
            (Mejora, "Los avisos de Crecimiento de Atrio llegan a la isla con su propio icono."),
        ],
    },
    Release {
        version: "0.5.1",
        date: "2026-12-04",
        changes: &[
            (Arreglo, "Al abrir una versión nueva de la isla, la que estaba abierta se cierra y la nueva toma su lugar."),
            (Arreglo, "Iniciar con Windows abre la última copia de la isla que usaste."),
            (Mejora, "Los avisos y la agenda de Hoy abren Atrio en la app instalada de tu PC, si la tienes, no en el navegador."),
        ],
    },
    Release {
        version: "0.5.0",
        date: "2026-12-04",
        changes: &[
            (Nuevo, "Tus avisos de Atrio llegan a la isla, según tus ajustes de notificaciones y No molestar."),
            (Nuevo, "Un clic en el aviso abre su página en Atrio y lo marca como leído en todos tus dispositivos."),
            (Mejora, "Interruptor Avisos de Atrio en Ajustes > General."),
        ],
    },
    Release {
        version: "0.4.0",
        date: "2026-12-03",
        changes: &[
            (Nuevo, "Focus en vivo: al iniciar, pausar o terminar en la isla, Diseños lo muestra en todos tus dispositivos."),
            (Nuevo, "Con Focus abierto, la isla muestra la sesión que corre en Diseños y la puedes tomar con Tomar aquí."),
            (Nuevo, "Versiones e historial de cambios en Ajustes > Acerca de, y un aviso de novedades al actualizar."),
        ],
    },
    Release {
        version: "0.3.0",
        date: "2026-12-03",
        changes: &[
            (Nuevo, "Focus registra cada bloque terminado en un proyecto de Diseños: horas del proyecto e historial de Pomodoro."),
            (Mejora, "Sin internet, los bloques esperan en la isla y se envían después."),
            (Mejora, "Focus queda todo en español."),
        ],
    },
    Release {
        version: "0.2.0",
        date: "2026-12-03",
        changes: &[
            (Nuevo, "Conexión con Atrio con un código que apruebas en atrio.rastudio.com.mx/isla."),
            (Nuevo, "Pestaña Hoy con tus publicaciones, tareas y vuelos del día."),
            (Mejora, "Avisos y menú de la bandeja en español."),
        ],
    },
    Release {
        version: "0.1.0",
        date: "2026-12-03",
        changes: &[
            (Nuevo, "Primera versión de Dynamic Atrio: música, Focus, tareas, archivos y sistema, en español."),
            (Nuevo, "Temas Atrio día y Atrio noche, con la letra de Atrio."),
            (Nuevo, "Ctrl+Alt+H oculta la isla por completo."),
        ],
    },
];

/// This version's first change, for the "Actualizado a" notice.
pub fn headline(version: &str) -> Option<&'static str> {
    CHANGELOG.iter().find(|r| r.version == version).and_then(|r| r.changes.first()).map(|(_, t)| *t)
}

/// "2026-12-03" → "3 dic 2026".
pub fn day(date: &str) -> String {
    const MONTHS: [&str; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"];
    let mut parts = date.split('-');
    let (Some(y), Some(m), Some(d)) = (parts.next(), parts.next(), parts.next()) else { return date.to_string() };
    match (m.parse::<usize>(), d.parse::<u32>()) {
        (Ok(m @ 1..=12), Ok(d)) => format!("{d} {} {y}", MONTHS[m - 1]),
        _ => date.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(v: &str) -> (u32, u32, u32) {
        let n: Vec<u32> = v.split('.').map(|p| p.parse().unwrap()).collect();
        (n[0], n[1], n[2])
    }

    #[test]
    fn the_first_entry_is_this_version() {
        assert_eq!(CHANGELOG[0].version, env!("CARGO_PKG_VERSION"), "bump Cargo.toml (and Cargo.lock) and add the entry on top together");
    }

    #[test]
    fn newest_first_with_changes_and_days() {
        for w in CHANGELOG.windows(2) {
            assert!(parts(w[0].version) > parts(w[1].version), "{} before {}", w[0].version, w[1].version);
            assert!(w[0].date >= w[1].date);
        }
        for r in CHANGELOG {
            assert!(!r.changes.is_empty(), "{}", r.version);
            assert_eq!(r.date.len(), 10, "{}", r.version);
            assert!(r.changes.iter().all(|(_, t)| !t.is_empty() && t.chars().count() <= 120), "{}: short lines", r.version);
        }
        assert_eq!(day("2026-12-03"), "3 dic 2026");
        assert_eq!(headline(CHANGELOG[0].version), Some(CHANGELOG[0].changes[0].1));
    }
}
