from django.db import migrations


class Migration(migrations.Migration):

    dependencies = [
        ("nabtelegramd", "0001_initial"),
    ]

    operations = [
        migrations.RemoveField(
            model_name="config",
            name="pairing_failures",
        ),
    ]
