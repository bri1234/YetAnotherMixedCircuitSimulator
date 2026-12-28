"""Read the saved root schematic path from an active KiCad 11 IPC session."""
import sys
from pathlib import Path


def saved_root(schematic):
    """Keep the CLI netlist and all displayed sheet instances on the same saved revision."""
    if schematic.is_document_modified():
        raise ValueError("ipc_save")
    hierarchy = schematic.get_hierarchy()
    path = Path(hierarchy.root.filename)
    if not path.is_absolute():
        project = Path(schematic.get_project().path)
        if project.is_file() or project.suffix == ".kicad_pro":
            project = project.parent
        path = project / path
    if not path.is_absolute() or path.suffix != ".kicad_sch" or not path.is_file():
        raise ValueError("ipc_path")
    return path.resolve()


if __name__ == "__main__":
    try:
        from kipy import KiCad

        client = KiCad()
        root = saved_root(client.get_schematic())
        sys.stdout.buffer.write(str(root).encode("utf-8"))
    except ValueError as error:
        sys.exit(str(error))
    except Exception as error:
        sys.exit(f"KiCad IPC: {error}")
