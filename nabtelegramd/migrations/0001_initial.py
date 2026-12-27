from django.db import migrations, models


class Migration(migrations.Migration):

    initial = True

    dependencies = []

    operations = [
        migrations.CreateModel(
            name="Config",
            fields=[
                (
                    "id",
                    models.AutoField(
                        auto_created=True,
                        primary_key=True,
                        serialize=False,
                        verbose_name="ID",
                    ),
                ),
                (
                    "token",
                    models.CharField(blank=True, default="", max_length=100),
                ),
                (
                    "bot_username",
                    models.CharField(blank=True, default="", max_length=64),
                ),
                (
                    "pairing_code",
                    models.CharField(blank=True, default="", max_length=9),
                ),
                ("pairing_expires", models.DateTimeField(null=True)),
                ("pairing_failures", models.IntegerField(default=0)),
                ("update_offset", models.BigIntegerField(null=True)),
            ],
        ),
        migrations.CreateModel(
            name="Account",
            fields=[
                (
                    "id",
                    models.AutoField(
                        auto_created=True,
                        primary_key=True,
                        serialize=False,
                        verbose_name="ID",
                    ),
                ),
                ("chat_id", models.BigIntegerField(unique=True)),
                ("name", models.CharField(max_length=100)),
                ("paired_at", models.DateTimeField(auto_now_add=True)),
            ],
            options={"ordering": ("paired_at",)},
        ),
    ]
