//! Interfaz de pantalla completa (estilo opencode) hecha con `crossterm`.
//!
//! Es deliberadamente ligera: solo texto y colores ANSI basicos, sin
//! animaciones ni imagenes, y repinta como mucho 20 veces por segundo para
//! que funcione en cualquier terminal y en PCs lentos.
//!
//! Estructura de la pantalla (alto = h, ancho = w):
//!
//! ```texto
//!  0            cabecera invertida: ocl + resumen + cwd
//!  1 ..= c      area de conversacion (con scroll)
//!  sep          separador
//!  ini .. fin   caja de entrada (1-3 lineas)
//!  h-1          barra de estado
//! ```

use crate::agent::{run_turn, Output};
use crate::config::Config;
use crate::session::Session;
use crate::types::Part;
use crossterm::cursor::{Hide, MoveTo, Show};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::queue;
use crossterm::style::{PrintStyledContent, Stylize};
use crossterm::terminal::{
    self, disable_raw_mode, enable_raw_mode, Clear, ClearType, EnterAlternateScreen,
    LeaveAlternateScreen,
};
use std::io::{stdout, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Intervalo minimo entre repintados (20 fps como maximo).
const FRAME_MS: u64 = 50;
/// Espera maxima del bucle de teclado.
const POLL_MS: u64 = 50;
/// Historial maximo en memoria; las lineas mas viejas se descartan.
const MAX_LINEAS: usize = 4000;
/// Prefijo de la caja de entrada.
const PROMPT: &str = "ocl> ";

// ---------------------------------------------------------------------------
// Estilos
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Estilo {
    Normal,
    Usuario,
    Gris,
    Ok,
    Err,
    Aviso,
    Info,
}

/// Una linea ya envuelta al ancho de la terminal.
#[derive(Clone)]
struct Linea {
    texto: String,
    estilo: Estilo,
}

#[derive(Default)]
struct Estado {
    lineas: Vec<Linea>,
    /// Texto del asistente que aun no ha terminado en salto de linea.
    parrafo: String,
}

// ---------------------------------------------------------------------------
// Pantalla: estado compartido entre la TUI y el bucle del agente
// ---------------------------------------------------------------------------

pub struct Pantalla {
    estado: Mutex<Estado>,
    /// Lineas desplazadas desde el final (0 = pegadas abajo).
    scroll: AtomicUsize,
    /// Lineas que caben en el area de conversacion (lo fija el repintado).
    pagina: AtomicUsize,
    dirty: AtomicBool,
    /// Ancho aproximado usado para envolver el texto.
    ancho: AtomicUsize,
    ocupado: AtomicBool,
    salir: AtomicBool,
}

impl Pantalla {
    fn nueva(ancho: usize) -> Pantalla {
        Pantalla {
            estado: Mutex::new(Estado::default()),
            scroll: AtomicUsize::new(0),
            pagina: AtomicUsize::new(1),
            dirty: AtomicBool::new(true),
            ancho: AtomicUsize::new(ancho.max(20)),
            ocupado: AtomicBool::new(false),
            salir: AtomicBool::new(false),
        }
    }

    /// Bloquea el estado sin paniquear si otro hilo lo dejo "envenenado".
    fn bloquear(&self) -> MutexGuard<'_, Estado> {
        match self.estado.lock() {
            Ok(g) => g,
            Err(envenenado) => envenenado.into_inner(),
        }
    }

    fn ancho_util(&self) -> usize {
        let a = self.ancho.load(Ordering::Relaxed);
        if a < 8 {
            8
        } else {
            a
        }
    }

    fn marcar(&self) {
        self.dirty.store(true, Ordering::Relaxed);
    }

    fn tomar_dirty(&self) -> bool {
        self.dirty.swap(false, Ordering::Relaxed)
    }

    fn total_lineas(&self) -> usize {
        let est = self.bloquear();
        est.lineas.len() + if est.parrafo.is_empty() { 0 } else { 1 }
    }

    /// Anade texto (ya sea de un mensaje del usuario, una herramienta, etc.).
    fn anadir(&self, texto: &str, estilo: Estilo) {
        let ancho = self.ancho_util();
        let trozos = envolver(texto, ancho);
        {
            let mut est = self.bloquear();
            for t in trozos {
                est.lineas.push(Linea { texto: t, estilo });
            }
            recortar_historial(&mut est.lineas);
        }
        self.marcar();
    }

    /// Cierra el parrafo pendiente del asistente (si lo hay).
    fn cerrar_parrafo(&self) {
        let ancho = self.ancho_util();
        {
            let mut est = self.bloquear();
            if est.parrafo.is_empty() {
                return;
            }
            let texto = std::mem::take(&mut est.parrafo);
            for t in envolver(&texto, ancho) {
                est.lineas.push(Linea {
                    texto: t,
                    estilo: Estilo::Normal,
                });
            }
            recortar_historial(&mut est.lineas);
        }
        self.marcar();
    }

    /// Linea de mensaje del usuario: `> texto`.
    fn usuario(&self, texto: &str) {
        self.anadir(&format!("> {}", texto), Estilo::Usuario);
    }
}

impl Output for Pantalla {
    fn stream(&self, text: &str) {
        if text.is_empty() {
            return;
        }
        let ancho = self.ancho_util();
        {
            let mut est = self.bloquear();
            est.parrafo.push_str(text);
            // Cada salto de linea cierra el parrafo en curso.
            while let Some(pos) = est.parrafo.find('\n') {
                let completo: String = est.parrafo.drain(..=pos).collect();
                let completo = completo.trim_end_matches('\n');
                for t in envolver(completo, ancho) {
                    est.lineas.push(Linea {
                        texto: t,
                        estilo: Estilo::Normal,
                    });
                }
                recortar_historial(&mut est.lineas);
            }
        }
        self.marcar();
    }

    fn newline(&self) {
        self.cerrar_parrafo();
        {
            let mut est = self.bloquear();
            est.lineas.push(Linea {
                texto: String::new(),
                estilo: Estilo::Normal,
            });
            recortar_historial(&mut est.lineas);
        }
        self.marcar();
    }

    fn tool_start(&self, name: &str, args: &str) {
        self.cerrar_parrafo();
        let args = recortar(args.trim(), 120);
        let texto = if args.is_empty() {
            format!("-> {}", name)
        } else {
            format!("-> {} {}", name, args)
        };
        self.anadir(&texto, Estilo::Gris);
    }

    fn tool_end(&self, ok: bool, ms: u128) {
        let marca = if ok { "ok" } else { "err" };
        let estilo = if ok { Estilo::Ok } else { Estilo::Err };
        self.anadir(&format!("<- {} {}ms", marca, ms), estilo);
    }

    fn warn(&self, msg: &str) {
        self.cerrar_parrafo();
        self.anadir(&format!("! {}", msg), Estilo::Aviso);
    }

    fn info(&self, msg: &str) {
        self.cerrar_parrafo();
        self.anadir(&format!("· {}", msg), Estilo::Info);
    }

    fn ok(&self, msg: &str) {
        self.cerrar_parrafo();
        self.anadir(&format!("+ {}", msg), Estilo::Ok);
    }
}

// ---------------------------------------------------------------------------
// Guarda de terminal: restaura siempre, tambien si hay error
// ---------------------------------------------------------------------------

struct Terminal;

impl Terminal {
    fn activar() -> Result<Terminal, String> {
        enable_raw_mode()
            .map_err(|e| format!("esta terminal no soporta el modo interactivo: {}", e))?;
        if let Err(e) = crossterm::execute!(stdout(), EnterAlternateScreen, Hide) {
            let _ = disable_raw_mode();
            return Err(format!(
                "esta terminal no soporta la pantalla completa: {}",
                e
            ));
        }
        Ok(Terminal)
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = crossterm::execute!(stdout(), Show, LeaveAlternateScreen);
        let _ = disable_raw_mode();
    }
}

// ---------------------------------------------------------------------------
// Arranque
// ---------------------------------------------------------------------------

/// Arranca la interfaz de pantalla completa. Devuelve Ok cuando el usuario sale.
pub fn run(cfg: &Config, sess: &mut Session, cwd: &Path) -> Result<(), String> {
    let _terminal = Terminal::activar()?;

    let pantalla = Pantalla::nueva(80);
    volcar_sesion(&pantalla, sess);
    if sess.messages.is_empty() {
        pantalla.anadir("escribe tu peticion y pulsa Enter (/exit para salir).", Estilo::Info);
    } else {
        pantalla.anadir(
            &format!("sesion {} · {} mensajes", sess.id, sess.messages.len()),
            Estilo::Info,
        );
    }
    pantalla.marcar();

    let mut input = String::new();

    // Primer pintado, sin esperar al primer evento.
    pintar(&pantalla, cfg, cwd, &input, false)?;
    let mut ultimo_pintado = Some(Instant::now());

    loop {
        if pantalla.salir.load(Ordering::Relaxed) {
            break;
        }

        // Repintado perezoso: solo si hay cambios y como mucho 20 fps.
        // El flag `dirty` solo se consume cuando de verdad se pinta.
        let toca = ultimo_pintado.map_or(true, |t| t.elapsed() >= Duration::from_millis(FRAME_MS));
        if toca && pantalla.tomar_dirty() {
            pintar(&pantalla, cfg, cwd, &input, false)?;
            ultimo_pintado = Some(Instant::now());
        }

        let hay_evento = event::poll(Duration::from_millis(POLL_MS))
            .map_err(|e| format!("no se pudo leer el teclado: {}", e))?;
        if !hay_evento {
            continue;
        }
        let evento = event::read().map_err(|e| format!("no se pudo leer el teclado: {}", e))?;
        let tecla = match evento {
            Event::Key(k) => k,
            _ => continue,
        };
        // En Windows cada tecla llega como pulsacion + liberacion.
        if tecla.kind == KeyEventKind::Release {
            continue;
        }
        let ctrl = tecla.modifiers.contains(KeyModifiers::CONTROL);

        match tecla.code {
            KeyCode::Char('c') if ctrl => break,
            KeyCode::Char('d') if ctrl => break,
            KeyCode::Char('u') if ctrl => {
                input.clear();
                pantalla.scroll.store(0, Ordering::Relaxed);
                pantalla.marcar();
            }
            KeyCode::Char(ch) if !ctrl => {
                input.push(ch);
                pantalla.marcar();
            }
            KeyCode::Backspace => {
                input.pop();
                pantalla.marcar();
            }
            KeyCode::Enter => {
                let texto = input.trim().to_string();
                if texto.is_empty() {
                    continue;
                }
                input.clear();
                if texto == "/exit" || texto == "/quit" || texto == "/salir" {
                    break;
                }
                pantalla.scroll.store(0, Ordering::Relaxed);
                pantalla.usuario(&texto);
                let resultado = turno(&pantalla, cfg, sess, cwd, &texto);
                if let Err(e) = resultado {
                    pantalla.anadir(&format!("! {}", e), Estilo::Err);
                }
                // Al terminar un turno se guarda la sesion en disco.
                if let Err(e) = sess.save() {
                    pantalla.anadir(&format!("! no se pudo guardar la sesion: {}", e), Estilo::Err);
                }
                pantalla.newline();
                pantalla.marcar();
            }
            KeyCode::PageUp => subir(&pantalla, usize::MAX),
            KeyCode::PageDown => bajar(&pantalla, usize::MAX),
            KeyCode::Up if ctrl => subir(&pantalla, 1),
            KeyCode::Down if ctrl => bajar(&pantalla, 1),
            _ => {}
        }
    }

    Ok(())
}

/// Pinta el historial de la sesion al arrancar, para no perder el contexto.
fn volcar_sesion(pantalla: &Pantalla, sess: &Session) {
    for msg in &sess.messages {
        for parte in &msg.parts {
            match parte {
                Part::Text { text } => {
                    if msg.role == "user" {
                        pantalla.usuario(text.trim());
                    } else {
                        pantalla.stream(text);
                        pantalla.newline();
                    }
                }
                Part::ToolCall {
                    name, arguments, ..
                } => pantalla.tool_start(name, arguments),
                Part::ToolResult { .. } => {}
            }
        }
    }
}

/// Sube el scroll (hacia lineas mas antiguas). `usize::MAX` = una pagina.
fn subir(pantalla: &Pantalla, cuanto: usize) {
    let pagina = pantalla.pagina.load(Ordering::Relaxed).max(1);
    let paso = if cuanto == usize::MAX { pagina } else { cuanto };
    let maximo = pantalla.total_lineas().saturating_sub(pagina);
    let actual = pantalla.scroll.load(Ordering::Relaxed);
    pantalla
        .scroll
        .store(actual.saturating_add(paso).min(maximo), Ordering::Relaxed);
    pantalla.marcar();
}

/// Baja el scroll (hacia el final). `usize::MAX` = una pagina.
fn bajar(pantalla: &Pantalla, cuanto: usize) {
    let pagina = pantalla.pagina.load(Ordering::Relaxed).max(1);
    let paso = if cuanto == usize::MAX { pagina } else { cuanto };
    let actual = pantalla.scroll.load(Ordering::Relaxed);
    pantalla
        .scroll
        .store(actual.saturating_sub(paso), Ordering::Relaxed);
    pantalla.marcar();
}

// ---------------------------------------------------------------------------
// Turno del agente: hilo aparte para poder seguir pintando el streaming
// ---------------------------------------------------------------------------

fn turno(
    pantalla: &Pantalla,
    cfg: &Config,
    sess: &mut Session,
    cwd: &Path,
    texto: &str,
) -> Result<(), String> {
    pantalla.ocupado.store(true, Ordering::SeqCst);
    pantalla.marcar();

    let mut resultado: Result<(), String> = Ok(());
    std::thread::scope(|alcance| {
        let hilo = alcance.spawn(move || run_turn(cfg, sess, texto, cwd, pantalla));
        let mut ultimo: Option<Instant> = None;
        while !hilo.is_finished() {
            // Mientras el agente trabaja solo se repinta el streaming (20 fps).
            let toca = ultimo.map_or(true, |t| t.elapsed() >= Duration::from_millis(FRAME_MS));
            if toca && pantalla.tomar_dirty() {
                let _ = pintar(pantalla, cfg, cwd, "", true);
                ultimo = Some(Instant::now());
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        resultado = match hilo.join() {
            Ok(r) => r,
            Err(_) => Err("el turno del agente se interrumpio de forma inesperada".to_string()),
        };
    });

    pantalla.ocupado.store(false, Ordering::SeqCst);
    pantalla.cerrar_parrafo();
    pantalla.marcar();
    resultado
}

// ---------------------------------------------------------------------------
// Dibujado
// ---------------------------------------------------------------------------

fn pintar(
    pantalla: &Pantalla,
    cfg: &Config,
    cwd: &Path,
    input: &str,
    ocupado: bool,
) -> Result<(), String> {
    let (w, h) = terminal::size().map_err(|e| format!("no se pudo medir la terminal: {}", e))?;
    let w = (w as usize).max(20);
    let h = (h as usize).max(8);
    pantalla.ancho.store(w, Ordering::Relaxed);

    // --- reparto de filas -------------------------------------------------
    let envoltura_input = envolver(input, w.saturating_sub(PROMPT.len()));
    let n_input = envoltura_input.len().clamp(1, 3);
    let desde = envoltura_input.len().saturating_sub(n_input);
    let input_lineas: Vec<String> = envoltura_input[desde..].to_vec();

    let fila_estado = h - 1;
    let fila_input_fin = h - 2;
    let fila_input_ini = fila_input_fin + 1 - n_input; // h >= 8 y n_input <= 3
    let fila_sep = fila_input_ini - 1;
    let capacidad = fila_sep.saturating_sub(1); // filas 1..=capacidad

    pantalla.pagina.store(capacidad, Ordering::Relaxed);

    // --- lineas visibles --------------------------------------------------
    let estado = pantalla.bloquear();
    let pendientes: Vec<Linea> = if estado.parrafo.is_empty() {
        Vec::new()
    } else {
        envolver(&estado.parrafo, w)
            .into_iter()
            .map(|t| Linea {
                texto: t,
                estilo: Estilo::Normal,
            })
            .collect()
    };
    let total = estado.lineas.len() + pendientes.len();
    let desplazamiento = pantalla
        .scroll
        .load(Ordering::Relaxed)
        .min(total.saturating_sub(capacidad));
    pantalla.scroll.store(desplazamiento, Ordering::Relaxed);
    let fin = total - desplazamiento;
    let inicio = fin.saturating_sub(capacidad);

    let mut out = stdout();
    let mut res: std::io::Result<()> = queue!(out, Hide);

    // --- fila 0: cabecera -------------------------------------------------
    let cabecera = ajustar(&format!(" ocl  {}  {}", cfg.summary(), cwd.display()), w);
    res = res.and_then(|_| {
        queue!(
            out,
            MoveTo(0, 0),
            PrintStyledContent(cabecera.black().on_cyan().bold())
        )
    });

    // --- area de conversacion --------------------------------------------
    for i in 0..capacidad {
        let fila = (1 + i) as u16;
        res = res.and_then(|_| queue!(out, MoveTo(0, fila)));
        if let Some(linea) = visible(&estado, &pendientes, inicio + i) {
            let texto = recortar(&linea.texto, w);
            res = res.and_then(|_| emitir(&mut out, &texto, linea.estilo));
        }
        res = res.and_then(|_| queue!(out, Clear(ClearType::UntilNewLine)));
    }

    // --- separador --------------------------------------------------------
    let sep = "-".repeat(w);
    res = res.and_then(|_| {
        queue!(
            out,
            MoveTo(0, fila_sep as u16),
            PrintStyledContent(sep.dark_grey())
        )
    });

    // --- caja de entrada --------------------------------------------------
    let ancho_texto = w.saturating_sub(PROMPT.len());
    for (i, linea) in input_lineas.iter().enumerate() {
        let fila = (fila_input_ini + i) as u16;
        res = res.and_then(|_| queue!(out, MoveTo(0, fila), Clear(ClearType::UntilNewLine)));
        if i == 0 {
            res = res.and_then(|_| queue!(out, PrintStyledContent(PROMPT.cyan().bold())));
        } else {
            res = res.and_then(|_| write!(out, "{}", " ".repeat(PROMPT.len())));
        }
        let texto = recortar(linea, ancho_texto);
        res = res.and_then(|_| write!(out, "{}", texto));
    }

    // --- barra de estado --------------------------------------------------
    let mut barra = if ocupado {
        String::from(" pensando... (espera)")
    } else {
        String::from(" Enter enviar  Ctrl+C salir  PgUp/PgDn scroll  Ctrl+U borrar linea")
    };
    if desplazamiento > 0 {
        barra.push_str(&format!("  [scroll {}]", desplazamiento));
    }
    let barra = recortar(&barra, w);
    res = res.and_then(|_| {
        queue!(
            out,
            MoveTo(0, fila_estado as u16),
            Clear(ClearType::UntilNewLine)
        )
    });
    if ocupado {
        res = res.and_then(|_| queue!(out, PrintStyledContent(barra.yellow().bold())));
    } else {
        res = res.and_then(|_| queue!(out, PrintStyledContent(barra.dark_grey())));
    }

    // --- cursor visible al final de la entrada ----------------------------
    let ultima = input_lineas.last().map(|l| l.chars().count()).unwrap_or(0);
    let col = (PROMPT.len() + ultima).min(w.saturating_sub(1)) as u16;
    res = res.and_then(|_| queue!(out, MoveTo(col, fila_input_fin as u16), Show));
    res = res.and_then(|_| out.flush());

    res.map_err(|e| format!("no se pudo dibujar la interfaz: {}", e))
}

/// Acceso a la linea `i` del conjunto (historial + parrafo pendiente).
fn visible<'a>(estado: &'a Estado, pendientes: &'a [Linea], i: usize) -> Option<&'a Linea> {
    if i < estado.lineas.len() {
        estado.lineas.get(i)
    } else {
        pendientes.get(i - estado.lineas.len())
    }
}

/// Escribe texto con el estilo indicado (colores ANSI basicos).
fn emitir<W: Write>(out: &mut W, texto: &str, estilo: Estilo) -> std::io::Result<()> {
    match estilo {
        Estilo::Normal => write!(out, "{}", texto),
        Estilo::Usuario => queue!(out, PrintStyledContent(texto.green().bold())),
        Estilo::Gris => queue!(out, PrintStyledContent(texto.dark_grey())),
        Estilo::Ok => queue!(out, PrintStyledContent(texto.green())),
        Estilo::Err => queue!(out, PrintStyledContent(texto.red())),
        Estilo::Aviso => queue!(out, PrintStyledContent(texto.yellow())),
        Estilo::Info => queue!(out, PrintStyledContent(texto.cyan())),
    }
}

// ---------------------------------------------------------------------------
// Texto: envolver, recortar y rellenar
// ---------------------------------------------------------------------------

/// Corta un texto en lineas de como mucho `ancho` caracteres, por palabras.
/// Si una palabra no cabe, se parte en trozos.
fn envolver(texto: &str, ancho: usize) -> Vec<String> {
    let ancho = if ancho < 8 { 8 } else { ancho };
    let mut salida: Vec<String> = Vec::new();

    for parrafo in texto.split('\n') {
        let limpio: String = parrafo
            .chars()
            .filter(|c| *c != '\r')
            .map(|c| if c == '\t' { ' ' } else { c })
            .collect();

        let mut linea = String::new();
        let mut usado = 0usize;

        for palabra in limpio.split(' ') {
            let largo = palabra.chars().count();
            if usado == 0 && largo <= ancho {
                linea.push_str(palabra);
                usado = largo;
                continue;
            }
            if usado > 0 && usado + 1 + largo <= ancho {
                linea.push(' ');
                linea.push_str(palabra);
                usado += 1 + largo;
                continue;
            }
            if usado > 0 {
                salida.push(std::mem::take(&mut linea));
            }
            // Las dos ramas siguientes siempre reasignan `usado`.
            if largo <= ancho {
                linea.push_str(palabra);
                usado = largo;
            } else {
                let chars: Vec<char> = palabra.chars().collect();
                let mut i = 0usize;
                while i + ancho < chars.len() {
                    salida.push(chars[i..i + ancho].iter().collect());
                    i += ancho;
                }
                let resto: String = chars[i..].iter().collect();
                usado = resto.chars().count();
                linea = resto;
            }
        }
        salida.push(linea);
    }
    salida
}

/// Deja el texto en como mucho `ancho` caracteres.
fn recortar(texto: &str, ancho: usize) -> String {
    if ancho == 0 {
        return String::new();
    }
    if texto.chars().count() <= ancho {
        return texto.to_string();
    }
    texto.chars().take(ancho).collect()
}

/// Recorta y rellena con espacios hasta `ancho` caracteres exactos.
fn ajustar(texto: &str, ancho: usize) -> String {
    let mut s = recortar(texto, ancho);
    let n = s.chars().count();
    if n < ancho {
        s.push_str(&" ".repeat(ancho - n));
    }
    s
}

/// Descarta las lineas mas antiguas si el historial crece demasiado.
fn recortar_historial(lineas: &mut Vec<Linea>) {
    if lineas.len() > MAX_LINEAS {
        let sobran = lineas.len() - MAX_LINEAS;
        lineas.drain(..sobran);
    }
}
