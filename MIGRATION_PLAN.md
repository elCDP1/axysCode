# Plan de evolución hacia una versión sólida en Rust

## Punto de partida

El proyecto actual ya es un prototipo Rust (edición 2021), con Ratatui, Crossterm y `tui-textarea`. Por ello no propongo portar otro programa ni reemplazarlo de una vez. La migración consiste en evolucionar esta base en cambios pequeños, manteniendo una aplicación ejecutable en cada etapa.

## Principios

1. Corregir primero los riesgos de pérdida de datos y los errores silenciosos.
2. Preservar el explorador en árbol, el editor en panel, los atajos y la confirmación de cambios sin guardar.
3. Mantener el TUI nativo y las dependencias actuales mientras sirvan bien.
4. Separar progresivamente la lógica de archivos y del editor de la interfaz, sin una arquitectura sobredimensionada.
5. Añadir tests a las reglas de texto y filesystem antes de ampliar operaciones destructivas.
6. Documentar lo que realmente funciona; no anunciar operaciones todavía pendientes.

## Qué conservar, modificar y crear

| Área | Decisión | Motivo / enfoque |
|---|---|---|
| Terminal TUI | Conservar Ratatui + Crossterm | Encaja con la meta y ya existe una interfaz operativa. Mantener `TerminalGuard`, mejorando restauración y errores según se amplíe el arranque. |
| Explorador visual | Conservar árbol plano bajo demanda | Es simple, comprensible y evita recorrer todo el sistema al iniciar. Añadir invariantes de selección, errores por entrada y atributos de tipo obtenidos una vez. |
| Editor | Conservar `tui-textarea` al inicio | Da cursor, selección, undo/redo y búsqueda sin crear un editor desde cero. Aislar su uso en `Editor` para permitir reevaluarlo más adelante. |
| Estado global | Modificar por etapas | Encapsular campos y centralizar transiciones/acciones para reducir estados inválidos sin reescribir todo `App`. |
| Entrada de teclado | Modificar | Extraer acciones semánticas y cubrir atajos con tests; decidir claramente Ctrl+C, Esc, modificadores extra y modo de búsqueda. |
| Apertura/clasificación | Rehacer con servicio de archivos pequeño | Usar metadatos/bytes con errores diferenciados y límites configurables; distinguir texto, binario, grande e ilegible. |
| Guardado | Rehacer antes de declarar fiable el editor | Escribir en temporal cercano, sincronizar y reemplazar con estrategia portable; conservar permisos y formato de saltos de línea donde sea viable; detectar fallo sin limpiar `dirty`. Documentar límites atómicos por plataforma. |
| Rutas y nombres | Mejorar gradualmente | Conservar `PathBuf`/`OsStr` end-to-end. Convertir a presentación con escape visual, no usar texto lossily para identificar archivos. |
| Operaciones del explorador | Crear tras endurecer lectura/guardado | Implementar crear/renombrar/copiar/mover/borrar en acciones pequeñas con confirmación, colisiones y errores visibles. |
| Configuración y logging | Aplazar | No son necesarios para una primera entrega estable. Añadir TOML o `tracing` cuando exista una necesidad concreta y un diseño mínimo. |
| Syntax highlighting | Aplazar | Primero validar edición y rendimiento. Tree-sitter agregaría peso y complejidad sin ser necesario para un editor inicial fiable. |

## Etapas sugeridas

### 0. Línea base y caracterización

- Confirmar compilación con la toolchain estable disponible y registrar problemas existentes.
- Añadir tests para orden del árbol, alternancia de ocultos, expansión/colapso, decisiones de confirmación, edición básica, detección de dirty y búsqueda.
- Mantener fixtures temporales y no tocar archivos reales.

### 1. Protección de datos

- Implementar escritura segura con errores explícitos y no perder el estado dirty si falla.
- Preservar si el documento termina en salto de línea y reconocer CRLF/LF; definir el comportamiento de archivos nuevos.
- Añadir pruebas que simulen destinos preexistentes, errores y permisos donde la plataforma lo permita.
- Definir manejo de archivo modificado externamente antes de guardar.

### 2. Lectura y navegación fiables

- Reportar fallos de lectura por entrada sin borrar silenciosamente otros resultados.
- Distinguir symlink de directorio real; adoptar política predeterminada segura para expansión de enlaces.
- Usar metadatos capturados una vez y manejar entradas que desaparecen entre lectura y uso.
- Mantener selección estable al contraer, refrescar o alternar ocultos.
- Presentar nombres no UTF-8 de forma segura sin alterar las rutas operativas.

### 3. Editor acotado y predecible

- Detectar archivos grandes antes de cargar, con mensaje claro y umbral definido.
- Distinguir errores de lectura de clasificación binaria; hacer explícita la opción de abrir/solo lectura más adelante.
- Arreglar el seguimiento de modificaciones para que corresponda a cambios reales.
- Validar y comunicar patrones de búsqueda erróneos.
- Añadir pruebas de límites de texto y guardado.

### 4. Operaciones esenciales de archivos

- Añadir crear archivo/directorio y renombrar con diálogo de entrada, validación de colisiones y resultado visible.
- Añadir copiar/mover, con confirmación de reemplazo y manejo de cruces entre sistemas de archivos.
- Añadir borrado con confirmación y sin seguir symlinks.
- Mantener estas operaciones fuera del renderer y probarlas sobre directorios temporales.

### 5. Experiencia y extensibilidad

- Mejorar layout adaptable, scroll/selección en árboles largos, ayuda y mensajes persistentes/temporales.
- Añadir múltiples documentos solo si el flujo de un único buffer ya es fiable y la experiencia lo requiere.
- Evaluar configuración TOML, logging y resaltado de sintaxis basándose en necesidades observadas.
- Revisar empaquetado Linux y actualizar documentación de instalación/uso.

## Arquitectura objetivo incremental

```text
main / terminal lifecycle
        |
App state + action/event dispatch
    /             \
FileTree       Editor / Buffer
    \             /
  filesystem service
        |
      PathBuf / std::fs

UI renderer: consume estado; no ejecuta operaciones de archivos
```

No hace falta crear un framework interno. Una capa `fs_ops` o equivalente puede empezar con funciones pequeñas para listar, inspeccionar, abrir y guardar. Los errores tipados se justifican cuando el flujo de UI deba actuar distinto para “no existe”, “sin permiso”, “conflicto” o “demasiado grande”; `anyhow` puede seguir en los bordes.

## Criterios para retirar una pieza

- No sustituir `tui-textarea` hasta demostrar con requisitos y pruebas que impide una capacidad prioritaria o una escritura fiable.
- No reemplazar Ratatui/Crossterm salvo bloqueo técnico concreto.
- No borrar una funcionalidad existente sin sustituir el flujo que usa el usuario y describir el cambio.
- Antes de aceptar cada etapa: `cargo fmt --check`, `cargo check`, `cargo test` y `cargo clippy`, además de revisión manual de los casos de error afectados.

