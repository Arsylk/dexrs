.class Lfx/java/naming/Both;
.super Lfx/java/naming/Left;
.source "SourceFile"

# interfaces
.implements Lfx/java/naming/Right;


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 74
    invoke-direct {p0}, Lfx/java/naming/Left;-><init>()V

    return-void
.end method


# virtual methods
.method public both()Ljava/lang/String;
    .registers 3

    .line 76
    iget-object p0, p0, Lfx/java/naming/Left;->g:Ljava/lang/String;

    sget-object v0, Lfx/java/naming/Right;->h:Ljava/lang/String;

    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string p0, "|"

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method
