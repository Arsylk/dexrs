.class public Lfx/java/naming/Fields;
.super Ljava/lang/Object;
.source "Fields.java"


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 19
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static all()Ljava/lang/String;
    .registers 7
    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/io/IOException;
        }
    .end annotation

    .line 22
    invoke-static {}, Lfx/java/naming/StaticSub;->both()Ljava/lang/String;

    move-result-object v0

    .line 23
    invoke-static {}, Lfx/java/naming/OtherReader;->read()Ljava/lang/String;

    move-result-object v1

    new-instance v2, Lfx/java/naming/ConstUser;

    invoke-direct {v2}, Lfx/java/naming/ConstUser;-><init>()V

    .line 24
    invoke-virtual {v2}, Lfx/java/naming/ConstUser;->both()Ljava/lang/String;

    move-result-object v2

    new-instance v3, Lfx/java/naming/Both;

    invoke-direct {v3}, Lfx/java/naming/Both;-><init>()V

    .line 25
    invoke-virtual {v3}, Lfx/java/naming/Both;->both()Ljava/lang/String;

    move-result-object v3

    .line 26
    invoke-static {}, Lfx/java/naming/Tee;->run()Ljava/lang/String;

    move-result-object v4

    new-instance v5, Lfx/java/naming/ShortTypes;

    invoke-direct {v5}, Lfx/java/naming/ShortTypes;-><init>()V

    .line 27
    invoke-virtual {v5}, Lfx/java/naming/ShortTypes;->first()Ljava/lang/Long;

    move-result-object v5

    new-instance v6, Ljava/lang/StringBuilder;

    invoke-direct {v6}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v6, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v6, "/"

    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    .line 22
    return-object v0
.end method
