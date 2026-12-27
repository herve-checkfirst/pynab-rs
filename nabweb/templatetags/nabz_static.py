import os

from django import template
from django.contrib.staticfiles import finders
from django.templatetags.static import static

register = template.Library()


@register.simple_tag
def nabz_static(path):
    """
    URL of a static file with ?v=<modification time>: browsers reload the
    files of the nabz theme as soon as an update changes them.
    """
    full_path = finders.find(path)
    version = int(os.path.getmtime(full_path)) if full_path else 0
    return f"{static(path)}?v={version}"
