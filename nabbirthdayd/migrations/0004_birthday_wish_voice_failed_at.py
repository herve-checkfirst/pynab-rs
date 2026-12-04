from django.db import migrations, models


class Migration(migrations.Migration):

    dependencies = [
        ("nabbirthdayd", "0003_birthday_message_voice"),
    ]

    operations = [
        migrations.RenameField(
            model_name="birthday",
            old_name="message",
            new_name="wish",
        ),
        migrations.AddField(
            model_name="birthday",
            name="voice_failed_at",
            field=models.DateTimeField(blank=True, null=True),
        ),
    ]
