.class public abstract Lfx/kotlin/classes/Animal;
.super Ljava/lang/Object;
.source "Classes.kt"

# interfaces
.implements Lfx/kotlin/classes/Named;


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u001a\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0000\n\u0002\u0010\u0008\n\u0002\u0008\u0005\n\u0002\u0010\u000e\n\u0002\u0008\u0002\u0008&\u0018\u00002\u00020\u0001B\u000f\u0012\u0006\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0004\u0008\u0004\u0010\u0005J\u0008\u0010\u0008\u001a\u00020\tH&J\u0008\u0010\n\u001a\u00020\tH\u0016J\u0008\u0010\u000b\u001a\u00020\u0003H\u0016R\u0011\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0006\u0010\u0007"
    }
    d2 = {
        "Lfx/kotlin/classes/Animal;",
        "Lfx/kotlin/classes/Named;",
        "legs",
        "",
        "<init>",
        "(I)V",
        "getLegs",
        "()I",
        "sound",
        "",
        "describe",
        "id"
    }
    k = 0x1
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# instance fields
.field private final legs:I


# direct methods
.method public constructor <init>(I)V
    .registers 2
    .param p1, "legs"    # I

    .line 98
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/kotlin/classes/Animal;->legs:I

    return-void
.end method


# virtual methods
.method public describe()Ljava/lang/String;
    .registers 5

    .line 100
    invoke-virtual {p0}, Lfx/kotlin/classes/Animal;->getName()Ljava/lang/String;

    move-result-object v0

    iget v1, p0, Lfx/kotlin/classes/Animal;->legs:I

    invoke-virtual {p0}, Lfx/kotlin/classes/Animal;->sound()Ljava/lang/String;

    move-result-object v2

    new-instance v3, Ljava/lang/StringBuilder;

    invoke-direct {v3}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v3, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v3, " has "

    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v1, " legs and says "

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public bridge getDisplay()Ljava/lang/String;
    .registers 2

    .line 98
    invoke-super {p0}, Lfx/kotlin/classes/Named;->getDisplay()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public final getLegs()I
    .registers 2

    .line 98
    iget v0, p0, Lfx/kotlin/classes/Animal;->legs:I

    return v0
.end method

.method public bridge greet()Ljava/lang/String;
    .registers 2

    .line 98
    invoke-super {p0}, Lfx/kotlin/classes/Named;->greet()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public id()I
    .registers 2

    .line 101
    iget v0, p0, Lfx/kotlin/classes/Animal;->legs:I

    return v0
.end method

.method public abstract sound()Ljava/lang/String;
.end method
