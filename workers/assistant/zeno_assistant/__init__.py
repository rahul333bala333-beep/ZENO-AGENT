"""ZENO assistant sidecar.

Runs as a private child process of the ZENO desktop broker. It never touches
the desktop: it only turns audio into text and (optionally) text into a
*proposed* intent that the broker validates and authorises independently.
"""

__version__ = "0.1.0"
