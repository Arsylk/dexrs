.class public final Lfx/kotlin/control/Expr$Neg;
.super Lfx/kotlin/control/Expr;
.source "Control.kt"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/kotlin/control/Expr;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Neg"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\"\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0002\u0008\u0008\n\u0002\u0010\u000b\n\u0000\n\u0002\u0010\u0000\n\u0000\n\u0002\u0010\u0008\n\u0000\n\u0002\u0010\u000e\u0008\u0086\u0008\u0018\u00002\u00020\u0001B\u000f\u0012\u0006\u0010\u0002\u001a\u00020\u0001\u00a2\u0006\u0004\u0008\u0003\u0010\u0004J\t\u0010\u0007\u001a\u00020\u0001H\u00c6\u0003J\u0013\u0010\u0008\u001a\u00020\u00002\u0008\u0008\u0002\u0010\u0002\u001a\u00020\u0001H\u00c6\u0001J\u0014\u0010\t\u001a\u00020\n2\u0008\u0010\u000b\u001a\u0004\u0018\u00010\u000cH\u00d6\u0083\u0004J\n\u0010\r\u001a\u00020\u000eH\u00d6\u0081\u0004J\n\u0010\u000f\u001a\u00020\u0010H\u00d6\u0081\u0004R\u0011\u0010\u0002\u001a\u00020\u0001\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0005\u0010\u0006"
    }
    d2 = {
        "Lfx/kotlin/control/Expr$Neg;",
        "Lfx/kotlin/control/Expr;",
        "e",
        "<init>",
        "(Lfx/kotlin/control/Expr;)V",
        "getE",
        "()Lfx/kotlin/control/Expr;",
        "component1",
        "copy",
        "equals",
        "",
        "other",
        "",
        "hashCode",
        "",
        "toString",
        ""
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
.field private final e:Lfx/kotlin/control/Expr;


# direct methods
.method public constructor <init>(Lfx/kotlin/control/Expr;)V
    .registers 3
    .param p1, "e"    # Lfx/kotlin/control/Expr;

    const-string v0, "e"

    invoke-static {p1, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 8
    const/4 v0, 0x0

    invoke-direct {p0, v0}, Lfx/kotlin/control/Expr;-><init>(Lkotlin/jvm/internal/DefaultConstructorMarker;)V

    iput-object p1, p0, Lfx/kotlin/control/Expr$Neg;->e:Lfx/kotlin/control/Expr;

    return-void
.end method

.method public static synthetic copy$default(Lfx/kotlin/control/Expr$Neg;Lfx/kotlin/control/Expr;ILjava/lang/Object;)Lfx/kotlin/control/Expr$Neg;
    .registers 4

    and-int/lit8 p2, p2, 0x1

    if-eqz p2, :cond_0

    iget-object p1, p0, Lfx/kotlin/control/Expr$Neg;->e:Lfx/kotlin/control/Expr;

    :cond_0
    invoke-virtual {p0, p1}, Lfx/kotlin/control/Expr$Neg;->copy(Lfx/kotlin/control/Expr;)Lfx/kotlin/control/Expr$Neg;

    move-result-object p0

    return-object p0
.end method


# virtual methods
.method public final component1()Lfx/kotlin/control/Expr;
    .registers 2

    iget-object v0, p0, Lfx/kotlin/control/Expr$Neg;->e:Lfx/kotlin/control/Expr;

    return-object v0
.end method

.method public final copy(Lfx/kotlin/control/Expr;)Lfx/kotlin/control/Expr$Neg;
    .registers 3

    const-string v0, "e"

    invoke-static {p1, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    new-instance v0, Lfx/kotlin/control/Expr$Neg;

    invoke-direct {v0, p1}, Lfx/kotlin/control/Expr$Neg;-><init>(Lfx/kotlin/control/Expr;)V

    return-object v0
.end method

.method public equals(Ljava/lang/Object;)Z
    .registers 6

    const/4 v0, 0x1

    if-ne p0, p1, :cond_0

    return v0

    :cond_0
    instance-of v1, p1, Lfx/kotlin/control/Expr$Neg;

    const/4 v2, 0x0

    if-nez v1, :cond_1

    return v2

    :cond_1
    move-object v1, p1

    check-cast v1, Lfx/kotlin/control/Expr$Neg;

    iget-object v3, p0, Lfx/kotlin/control/Expr$Neg;->e:Lfx/kotlin/control/Expr;

    iget-object v1, v1, Lfx/kotlin/control/Expr$Neg;->e:Lfx/kotlin/control/Expr;

    invoke-static {v3, v1}, Lkotlin/jvm/internal/Intrinsics;->areEqual(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result v1

    if-nez v1, :cond_2

    return v2

    :cond_2
    return v0
.end method

.method public final getE()Lfx/kotlin/control/Expr;
    .registers 2

    .line 8
    iget-object v0, p0, Lfx/kotlin/control/Expr$Neg;->e:Lfx/kotlin/control/Expr;

    return-object v0
.end method

.method public hashCode()I
    .registers 2

    iget-object v0, p0, Lfx/kotlin/control/Expr$Neg;->e:Lfx/kotlin/control/Expr;

    invoke-virtual {v0}, Lfx/kotlin/control/Expr;->hashCode()I

    move-result v0

    return v0
.end method

.method public toString()Ljava/lang/String;
    .registers 4

    iget-object v0, p0, Lfx/kotlin/control/Expr$Neg;->e:Lfx/kotlin/control/Expr;

    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    const-string v2, "Neg(e="

    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v1, ")"

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
