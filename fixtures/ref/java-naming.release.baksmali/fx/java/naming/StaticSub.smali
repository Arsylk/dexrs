.class Lfx/java/naming/StaticSub;
.super Lfx/java/naming/StaticBase;
.source "Fields.java"


# static fields
.field static d:Ljava/lang/String; = "C.d"


# direct methods
.method static constructor <clinit>()V
    .registers 0

    return-void
.end method

.method constructor <init>()V
    .registers 1

    .line 37
    invoke-direct {p0}, Lfx/java/naming/StaticBase;-><init>()V

    return-void
.end method

.method static both()Ljava/lang/String;
    .registers 3

    .line 41
    sget-object v0, Lfx/java/naming/StaticSub;->c:Ljava/lang/String;

    sget-object v1, Lfx/java/naming/StaticSub;->d:Ljava/lang/String;

    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string v0, "|"

    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v2, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
