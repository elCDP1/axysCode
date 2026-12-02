# Changelog

## v1.1.2

- Sincroniza el área visible del editor tras redimensionar la terminal para que el ratón siga apuntando a las líneas correctas.
- Restaura el texto seleccionado si una acción de teclado cambia de modo mientras se arrastra una selección con el ratón.
- Añadidas pruebas para el redimensionado del editor y la cancelación segura del movimiento de texto.

## v1.1.1

- Añadida cabecera de marca y barra visible con guardar, copiar, cortar, pegar, deshacer, rehacer y buscar.
- Añadido soporte de ratón para seleccionar y desplazarse por el texto; doble clic abre elementos del navegador.
- `Ctrl+Tab` alterna el foco entre editor y navegador; el editor conserva un solo documento y confirma antes de reemplazar cambios pendientes.
- Mejorada la navegación con izquierda/derecha, teclas de página y restauración de selección al volver o actualizar.
- Corregidos el corte sin selección y el indicador de cambios tras deshacer/rehacer.
- Añadido paquete binario Arch/CachyOS.

## v1.1.0

- Añadido inicio directo desde una ruta de archivo o carpeta.
- Añadida navegación entre carpetas, búsqueda recursiva de nombres, filtro local, orden por nombre/tamaño/fecha y actualización de listados.
- Añadidas creación, copia recursiva, movimiento, renombrado, borrado confirmado e información del elemento.
- Añadidas pestañas de documentos y reemplazo literal.
- Protegido el guardado frente a interrupciones, cambios externos, pérdida de finales de línea y sobrescritura de destinos de operaciones.
- Añadido F6 como alternativa a Ctrl+Tab para cambiar el foco.
- Añadidas pruebas de filesystem, árbol, editor y flujos de entrada.

