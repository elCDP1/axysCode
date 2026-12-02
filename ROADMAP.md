# Roadmap de axysCode

## Entregado en v1.1.2

- Sincronización del área visible del editor tras cambios de tamaño de terminal.
- Recuperación segura del texto al cancelar una operación de arrastre con el ratón.

## Entregado en v1.1.1

- Interfaz con marca y atajos principales visibles bajo el editor; funciones avanzadas en `?`.
- Selección de texto con ratón, foco alterno con Ctrl+Tab y un documento abierto con confirmación al reemplazar cambios.
- Navegación con teclado y ratón, restauración de selección al volver o actualizar.
- Paquete de instalación Arch/CachyOS.

## Entregado en v1.1.0

- Árbol de carpetas con expansión, navegación por raíz, archivos ocultos, filtro local, búsqueda recursiva de nombres, orden por nombre/tamaño/fecha y actualización.
- Crear archivos y directorios; renombrar; copiar recursivamente; mover; borrar con confirmación; inspeccionar información y tamaños de directorios bajo demanda.
- Editar un documento, guardar de forma segura, detectar cambios externos, preservar finales LF/CRLF, buscar y reemplazar texto literal.
- Inicio por ruta de archivo o carpeta y navegación de teclado con F6.

## P2 — Experiencia de uso

- Permitir ocultar/redimensionar paneles.
- Mostrar permisos POSIX completos, tamaño y fechas en formato local.
- Añadir vista previa para archivos binarios y contenido de texto sin abrir.

## P3 — Editor

- Añadir resaltado sintáctico básico tras decidir una implementación ligera.
- Añadir reemplazo con patrones y opciones de búsqueda.
- Evaluar modo solo lectura y recarga/fusión ante cambios externos.
- Añadir detección de tipo de archivo y resalte ligero.

## P4 — Configuración y distribución

- Preferencias persistentes para tema, atajos y opciones de árbol.
- Diagnóstico opcional a archivo.
- Automatizar paquetes para otras distribuciones Linux.

## Criterio de calidad

Cada etapa debe mantener una aplicación compilable y superar `cargo fmt --check`, `cargo check`, `cargo test` y `cargo clippy --all-targets -- -D warnings`. Las pruebas de filesystem usan directorios temporales.
