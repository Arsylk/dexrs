.class Lfx/java/naming/ConstUser;
.super Ljava/lang/Object;
.source "Fields.java"

# interfaces
.implements Lfx/java/naming/Consts;


# instance fields
.field f:Ljava/lang/String;


# direct methods
.method constructor <init>()V
    .registers 2

    .line 57
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 58
    const-string v0, "D.f"

    iput-object v0, p0, Lfx/java/naming/ConstUser;->f:Ljava/lang/String;

    return-void
.end method


# virtual methods
.method both()Ljava/lang/String;
    .registers 4

    .line 61
    sget-object v0, Lfx/java/naming/ConstUser;->e:Ljava/lang/String;

    iget-object v1, p0, Lfx/java/naming/ConstUser;->f:Ljava/lang/String;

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
