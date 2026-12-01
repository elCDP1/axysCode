# Arquitectura de axysCode

## Ejecución

`main.rs` acepta una carpeta o archivo inicial. Para un archivo prepara su carpeta como raíz y abre el documento. Después activa Crossterm y crea `TerminalGuard`, cuyo `Drop` restaura modo raw, pantalla alternativa y cursor si hay errores o pánicos.

`App` conserva estado de la interfaz y el bucle principal dibuja un frame, lee eventos Crossterm y los pasa a `input.rs`. La entrada despacha por modo (normal, búsqueda, prompt, información o confirmación) y panel enfocado. Los mensajes de error recuperables aparecen en la barra inferior.

## Fronteras de módulos

- `tree.rs`: estado de navegación, lista visible plana, expansión bajo demanda, raíz actual, ocultos, filtro local, búsqueda recursiva y orden.
- `fs_ops.rs`: operaciones de filesystem, inspección de metadatos y reglas de colisión. Los prompts y el renderer no hacen mutaciones directas.
- `editor.rs`: buffers y su ciclo de vida; cada buffer mantiene `PathBuf`, ruta de escritura resuelta, contenido, fin de línea, estado sucio y widget `TextArea`.
- `input.rs`: traduce eventos a operaciones de dominio y transiciones de estado.
- `ui.rs`: renderiza estado de forma de solo lectura (excepto consultas visuales ya preparadas); no crea, mueve ni borra archivos.

## Explorador y archivos

El árbol lee solo el directorio visible y añade hijos al expandir. Entrar a una carpeta cambia la raíz de navegación; `Backspace` vuelve al padre. Los symlinks se identifican y no se recorren como carpetas. La búsqueda de nombres recorre carpetas reales sin seguir enlaces, ignora ocultos según preferencia y se detiene después de 50.000 entradas. Las operaciones de copia/movimiento no reemplazan destinos existentes. Copiar directorios mantiene symlinks como symlinks; el borrado recursivo no atraviesa enlaces.

La información del elemento se calcula bajo demanda. El tamaño recursivo de una carpeta se omite si la lectura falla o supera el límite de 50.000 entradas.

## Editor

El editor mantiene varios buffers simultáneos; `[` y `]` cambian el activo, y las pestañas indican nombre y modificaciones pendientes. Abrir otro documento no destruye el buffer anterior. Cerrar uno sucio o salir solicita guardar, descartar o cancelar. Al salir, guardar persiste todos los buffers sucios.

Los documentos se abren como UTF-8 y se limitan a 2 MiB. Se rechazan bytes NUL. Se conservan LF/CRLF y la línea final, que puede añadirse o quitarse durante la edición. Guardar compara el contenido del disco con lo leído al abrir, escribe un temporal en el mismo directorio, sincroniza y renombra sobre el destino. Un cambio externo bloquea el guardado para evitar sobrescribirlo a ciegas.

La búsqueda del editor usa patrones regex mediante `tui-textarea`; reemplazar usa texto literal. La coloración sintáctica por lenguaje aún no está incluida.

## Límites deliberados

- Operaciones filesystem y renderizado son síncronos; las búsquedas y tamaños tienen límites de entradas para evitar recorridos ilimitados.
- Reemplazo atómico requiere que temporal y destino estén en el mismo filesystem. Si el rename del sistema falla, se conserva el documento original y se informa el error.
- El tracking de cambio externo compara el contenido cargado; todavía no hay recarga automática ni fusión.
- La interfaz sigue siendo una aplicación TUI; no hay servicio background, configuración persistente ni resaltado Tree-sitter.

