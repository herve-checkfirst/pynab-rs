from django.db import migrations, models


class Migration(migrations.Migration):

    dependencies = [
        ("nabbirthdayd", "0002_alter_birthday_options"),
    ]

    operations = [
        migrations.AddField(
            model_name="birthday",
            name="message",
            field=models.CharField(blank=True, default="", max_length=200),
        ),
        migrations.AddField(
            model_name="birthday",
            name="voice_request",
            field=models.IntegerField(blank=True, null=True),
        ),
        migrations.AddField(
            model_name="birthday",
            name="voice_request_text",
            field=models.CharField(blank=True, default="", max_length=300),
        ),
        migrations.AddField(
            model_name="birthday",
            name="voice_error",
            field=models.CharField(blank=True, default="", max_length=300),
        ),
    ]
