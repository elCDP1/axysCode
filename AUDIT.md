# Auditoría técnica de axysCode

Fecha: 2026-12-01  
Alcance: revisión estática del repositorio presente. No se modificó código ni se ejecutaron pruebas o compilaciones.

> Esta auditoría describe la línea base anterior a la implementación iniciada después. Los cambios posteriores están resumidos al final; las observaciones históricas no describen necesariamente el estado actual.

## Resumen

El repositorio ya contiene un prototipo pequeño escrito en Rust: explorador TUI en forma de árbol y editor de un único documento. No existe aquí una versión anterior en otro lenguaje que haya que portar. La evolución propuesta consiste en consolidar y ampliar esta base, conservando el flujo visual y las operaciones que ya son útiles.

La implementación tiene una separación inicial razonable (`app`, `input`, `tree`, `editor`, `ui`) y resuelve con cuidado algunos casos de fallo. Aún no es una herramienta fiable para editar archivos importantes: guarda directamente truncando el destino, normaliza saltos de línea, carece de protección para archivos grandes y algunas operaciones del árbol ocultan errores.

## Estructura y tecnologías

| Ruta | Función observada |
|---|---|
| `Cargo.toml`, `Cargo.lock` | Paquete Rust 2021 y versiones bloqueadas de dependencias. |
| `src/main.rs` | Entrada, activación de modo raw y pantalla alternativa, guard de restauración y arranque en el directorio actual. |
| `src/app.rs` | Estado global, modos, foco y bucle de dibujo/lectura de eventos. |
| `src/input.rs` | Despacho de teclado por modo y panel, flujo de confirmación y heurística de texto/binario. |
| `src/tree.rs` | Navegación con lista plana de nodos visibles y expansión/cierre de directorios. |
| `src/editor.rs` | Buffer basado en `tui-textarea`, apertura y guardado de un archivo. |
| `src/ui.rs` | Dibujo Ratatui del explorador, editor, barras de estado y diálogos. |
| `README.md` | Descripción, mapa de módulos, atajos y decisiones actuales. |
| `LICENSE`, `.gitignore` | Licencia y exclusión de artefactos de compilación. |

El inventario observado no incluye pruebas, configuración, registros de cambios, arquitectura formal ni módulos separados para operaciones de archivos. `AGENTS.md` establece criterios de evolución y calidad.

Lenguajes y tecnologías:

- Rust estable, edición 2021.
- Crossterm para terminal y eventos; Ratatui para interfaz; `tui-textarea` para edición y búsqueda.
- `anyhow` para propagación y contexto de errores.
- Dependencias visibles en `Cargo.toml`: `anyhow`, `crossterm`, `ratatui`, `tui-textarea` con funciones `crossterm` y `search`. La función `search` habilita búsqueda regex opcional en `tui-textarea`.
- No se ven dependencias directas de configuración, logging, Tree-sitter o manejo especializado de texto.

## Arquitectura y flujo de ejecución

`main` habilita el modo raw y la pantalla alternativa bajo `TerminalGuard`, obtiene el directorio actual, construye `App` y ejecuta el bucle. El guard intenta restaurar modo raw, pantalla y cursor en cualquier salida, incluidos errores y pánicos. El bucle dibuja en cada iteración y luego espera un evento; procesa teclas distintas de `Release`.

`App` reúne `FileTree`, `Editor`, foco, modo y mensaje temporal. `input` contiene casi toda la lógica de acciones, mientras los modelos del árbol y editor mantienen algunas operaciones propias. `ui` recibe estado inmutable y dibuja. Es una separación válida para el tamaño actual, aunque el estado público facilita modificar invariantes desde cualquier módulo y `input.rs` combina navegación, edición, clasificación, búsqueda y confirmaciones.

Modos: `Normal`, `Search`, `Help` y `ConfirmDiscard`. El diálogo aplaza salir, cerrar o abrir otro archivo hasta que se decide guardar, descartar o cancelar. Los errores recuperables suelen aparecer como mensajes de estado.

## Explorador de archivos

- Arranca en el directorio de trabajo actual; lee sus entradas y ordena directorios antes que archivos, alfabéticamente dentro de cada grupo.
- Mantiene un vector plano. Expandir inserta hijos contiguos con profundidad; contraer drena descendientes. Solo se expande un nivel por acción.
- `↑/↓` mueve selección, `Enter` expande/contrae o abre archivos, `h` alterna ocultos.
- Lee hijos antes de marcar un directorio expandido y reconstruye antes de cambiar el estado al alternar ocultos. Esto evita estados parciales ante errores de lectura de directorio.
- El punto de entrada actual es el directorio de inicio, no navegación por rutas arbitrarias del sistema. No hay creación, movimiento, borrado, renombrado, filtros ni información detallada.

Riesgos observados:

- `read_dir_sorted` descarta errores individuales de `ReadDir` mediante `filter_map(|e| e.ok())`: el usuario puede ver una lista incompleta sin explicación.
- `Path::is_dir` sigue enlaces simbólicos. La interfaz puede expandir un enlace a directorio; enlaces circulares pueden permitir navegación repetida por el mismo ciclo. No hay política explícita para distinguir symlink y directorio real.
- `FlatNode` guarda el nombre como `String` con `to_string_lossy`; nombres no UTF-8 se muestran con sustituciones, aunque `PathBuf` conserva el camino real. El filtrado de ocultos también usa conversión lossy.
- Se realizan consultas de tipo repetidas (`is_dir`) durante ordenación y creación de nodo; errores de metadatos quedan reducidos a `false` y la ordenación puede cambiar si el árbol cambia durante la lectura.
- Contraer un nodo puede dejar el cursor apuntando a otra fila lógica tras eliminar hijos; el cursor no se reposiciona expresamente.
- `toggle_node` indexa directamente y presupone que hay selección; el handler sí consulta `current_node()` antes de invocarlo, pero esa precondición no está protegida dentro del método.

## Editor integrado

- Solo hay un `Buffer` activo. Abrir otro reemplaza al actual, con diálogo si está marcado como modificado.
- El contenido se carga con `read_to_string`; errores de lectura no se convierten en buffer vacío, decisión correcta para evitar sobrescribir un archivo ilegible por accidente.
- `tui-textarea` ofrece cursor, selección, undo/redo, operaciones de edición, búsqueda y resaltado de coincidencias. Se configura número de línea y estilos.
- `Ctrl+S` usa `fs::write`. El indicador `dirty` lo actualiza el manejador según el resultado de acciones del componente; guardar lo limpia.
- Se considera binario un archivo si hay NUL en los primeros 512 bytes. Esta detección se hace antes de la apertura desde el explorador.

Riesgos observados:

- `fs::write` trunca y escribe directamente el archivo existente. Un error o interrupción puede dejarlo vacío o parcialmente escrito. No comprueba cambios externos ni evita sobrescrituras inesperadas.
- `content.lines()` elimina los terminadores y `join("\n")` reconstruye el texto. Guardar pierde el salto de línea final y cambia CRLF a LF; el formato original no se conserva.
- No hay límite de tamaño ni lectura incremental. Un archivo grande puede consumir mucha memoria o bloquear el TUI; la detección de NUL no protege frente a esto.
- UTF-8 inválido se rechaza, aunque algunos archivos considerados texto en otros editores usan codificaciones distintas.
- La heurística de 512 bytes puede clasificar mal archivos binarios sin NUL inicial o archivos de texto que comienzan con NUL por motivos ajenos a su contenido. Los errores de apertura dentro de `is_text_file` se presentan como “Binary file”, ocultando la causa real.
- No hay estados explícitos para solo lectura, conflicto externo, archivo nuevo, guardado seguro o formato de fin de línea.
- El buffer mantiene `dirty` manualmente; debe revisarse que todas las acciones mutadoras de `tui-textarea` lo informen y que los atajos no marquen sucio cuando no hubo cambio. Por ejemplo Ctrl+X marca sucio aunque no haya selección o contenido borrado.

## Eventos y teclado

La lectura es bloqueante y síncrona. La aplicación ignora eventos de liberación, conserva pulsaciones/repeticiones y despacha por modo y foco. Los atajos principales están implementados explícitamente; el resto se deriva a `input_without_shortcuts`, evitando importar sin querer los atajos Emacs de la biblioteca.

Fortalezas: modos explícitos, confirmación reutilizable para tres acciones, atajos visibles en ayuda y errores de guardar mostrados sin cerrar inmediatamente.

Problemas y límites:

- En modo ayuda cualquier tecla la cierra y se consume; comportamiento simple, pero no se comunica en un pie cuando la ventana es pequeña.
- Búsqueda usa regex a través de la biblioteca; se ignora el resultado de `set_search_pattern`, por lo que un patrón inválido no genera mensaje claro.
- La búsqueda hace `clone()` de la consulta en cada actualización para resolver el préstamo, coste pequeño pero evitable.
- `Ctrl+C` se asigna a copiar, lo que elimina la expectativa común de interrumpir/salir; `Esc` sirve para salir. El portapapeles depende del soporte interno de `tui-textarea`, no se documenta si integra el portapapeles del sistema.
- Se comparan modificadores exactos (`NONE`, `CONTROL`, `SHIFT`), de modo que combinaciones con modificadores adicionales pueden no activar el atajo esperado.
- No se gestionan explícitamente resize, mouse, foco del terminal ni señales en el bucle. Ratatui puede gestionar dimensiones al redibujar, pero no hay una acción de estado asociada al evento de resize.

## Rutas y operaciones de archivos

El código conserva rutas como `PathBuf` para operaciones, pero su presentación usa `display` y los nombres se convierten a texto lossily. La ruta raíz inicial procede de `current_dir`. Apertura usa lectura UTF-8; guardado sobrescribe el mismo destino. No hay operaciones destructivas del explorador ni manejo de colisiones.

Conviene construir un servicio pequeño de archivos que centralice lectura de metadatos, listado con errores, clasificación de contenido, escritura segura y mensajes de error. Debe basarse en `Path`/`OsStr`, conservar rutas no UTF-8 y no seguir enlaces recursivamente sin una política clara.

## Dependencias y mantenimiento

Las dependencias son coherentes con un TUI Rust pequeño. No se justifica reemplazarlas de inmediato. Ratatui/Crossterm forman una combinación apropiada; `tui-textarea` acelera la entrega de capacidades editoriales, aunque acopla el modelo a sus decisiones de guardado, búsqueda y portapapeles. `anyhow` funciona bien en el borde de aplicación, pero las operaciones del dominio pueden beneficiarse de errores tipados si requieren decisiones distintas según el fallo.

El perfil release activa optimización, LTO, strip y un codegen unit. Favorece un binario pequeño/rápido, con compilación release más lenta; es una decisión razonable para distribución, no necesaria para desarrollo.

No se ejecutaron `cargo check`, pruebas, `fmt` ni `clippy`: esta auditoría fue de lectura estática y no certifica que el estado compile.

## Funcionalidades que merece la pena conservar

- TUI nativa con Ratatui y entrada Crossterm.
- Presentación de árbol a la izquierda y editor a la derecha, con separación visual y foco evidente.
- Árbol plano con expansión bajo demanda: simple y eficiente para directorios moderados.
- Lectura antes de mutar el estado del árbol.
- Confirmación genérica de cambios sin guardar para salir, cerrar y abrir otro documento.
- Rechazo explícito de errores de lectura en lugar de abrir como vacío.
- Manejo de teclado propio para el movimiento del cursor y estados de interacción separados.
- `TerminalGuard` para recuperar el terminal en errores y pánicos.
- Mensajes de error en la interfaz para operaciones recuperables.

## Diagnóstico priorizado

1. **Alta:** escritura directa puede dañar documentos y no preserva finales de línea.
2. **Alta:** límite ausente para archivos grandes y clasificación de texto limitada.
3. **Alta:** errores de entradas individuales del directorio se ocultan; política de symlinks no explícita.
4. **Media:** `dirty` manual puede quedar incoherente y Ctrl+X puede marcar cambios inexistentes.
5. **Media:** búsqueda ignora errores de patrón y el resultado de cierre/limpieza.
6. **Media:** estado del árbol puede desajustarse ante cambios externos del filesystem y cursor al contraer.
7. **Media:** estado concentrado en estructuras públicas y despacho de teclas extenso.
8. **Baja:** interfaz y diálogos usan tamaños fijos y asumen dimensiones razonables; en terminales muy estrechos/altos los controles pueden comprimirse o recortarse.

## Cambios realizados después de esta auditoría

- Guardado atómico, preservación de finales de línea y detección de modificaciones externas.
- Navegación por directorios, búsqueda recursiva de nombres (con límite de 50.000 entradas), filtro local, orden por nombre/tamaño/fecha e información del elemento.
- Crear, copiar recursivamente, mover, renombrar y eliminar con confirmación; protección de destinos existentes y symlinks.
- En v1.1.0 se probaron pestañas; en v1.1.1 se volvió a un solo documento para que el flujo de abrir y confirmar cambios sea claro.
- Inicio desde ruta de archivo o carpeta, foco alterno con Ctrl+Tab, captura del ratón, selección y arrastre de texto.
- Barra de acciones comunes, navegación ampliada y estado sucio recalculado según el contenido real.
- Las pruebas y comprobaciones actuales se registran en el resumen de implementación; no se ejecutaron en la auditoría de línea base.

