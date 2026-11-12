.class Lfx/java/naming/Both;
.super Lfx/java/naming/Left;
.source "Fields.java"

# interfaces
.implements Lfx/java/naming/Right;


# direct methods
.method constructor <init>()V
    .registers 1

    .line 74
    invoke-direct {p0}, Lfx/java/naming/Left;-><init>()V

    return-void
.end method


# virtual methods
.method both()Ljava/lang/String;
    .registers 4

    .line 76
    iget-object v0, p0, Lfx/java/naming/Both;->g:Ljava/lang/String;

    sget-object v1, Lfx/java/naming/Both;->h:Ljava/lang/String;

    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v2, "|"

    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
