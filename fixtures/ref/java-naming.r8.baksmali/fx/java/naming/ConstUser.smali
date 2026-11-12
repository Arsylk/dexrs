.class Lfx/java/naming/ConstUser;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lfx/java/naming/Consts;


# instance fields
.field f:Ljava/lang/String;


# direct methods
.method public constructor <init>()V
    .registers 2

    .line 57
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 58
    const-string v0, "D.f"

    iput-object v0, p0, Lfx/java/naming/ConstUser;->f:Ljava/lang/String;

    return-void
.end method


# virtual methods
.method public both()Ljava/lang/String;
    .registers 3

    .line 61
    sget-object v0, Lfx/java/naming/Consts;->e:Ljava/lang/String;

    iget-object p0, p0, Lfx/java/naming/ConstUser;->f:Ljava/lang/String;

    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string v0, "|"

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method
