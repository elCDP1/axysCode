# Roadmap de axysCode

## Entregado en v1.1.0

- Árbol de carpetas con expansión, navegación por raíz, archivos ocultos, filtro local, búsqueda recursiva de nombres, orden por nombre/tamaño/fecha y actualización.
- Crear archivos y directorios; renombrar; copiar recursivamente; mover; borrar con confirmación; inspeccionar información y tamaños de directorios bajo demanda.
- Editar varios documentos con pestañas, guardar de forma segura, detectar cambios externos, preservar finales LF/CRLF, buscar y reemplazar texto literal.
- Inicio por ruta de archivo o carpeta y navegación de teclado con F6.

## P2 — Experiencia de uso

- Recordar selección al actualizar, filtrar y volver desde una carpeta.
- Mejorar distribución en terminales pequeños y permitir ocultar/redimensionar paneles.
- Mostrar permisos POSIX completos, tamaño y fechas en formato local.
- Añadir vista previa para archivos binarios y contenido de texto sin abrir.

## P3 — Editor

- Añadir resaltado sintáctico básico tras decidir una implementación ligera.
- Añadir reemplazo con patrones y opciones de búsqueda.
- Evaluar modo solo lectura y recarga/fusión ante cambios externos.
- Mantener pruebas de selección, undo/redo y flujos con múltiples buffers.

## P4 — Configuración y distribución

- Preferencias persistentes para tema, atajos y opciones de árbol.
- Diagnóstico opcional a archivo.
- Preparar paquetes Linux, incluida evaluación de Arch Linux.

## Criterio de calidad

Cada etapa debe mantener una aplicación compilable y superar `cargo fmt --check`, `cargo check`, `cargo test` y `cargo clippy --all-targets -- -D warnings`. Las pruebas de filesystem usan directorios temporales.
