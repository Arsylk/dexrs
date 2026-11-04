.class public final Lfx/kotlin/control/Expr$Neg;
.super Lfx/kotlin/control/Expr;
.source "SourceFile"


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

    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    const/4 v0, 0x0

    .line 8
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
    .registers 1

    iget-object p0, p0, Lfx/kotlin/control/Expr$Neg;->e:Lfx/kotlin/control/Expr;

    return-object p0
.end method

.method public final copy(Lfx/kotlin/control/Expr;)Lfx/kotlin/control/Expr$Neg;
    .registers 2

    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    new-instance p0, Lfx/kotlin/control/Expr$Neg;

    invoke-direct {p0, p1}, Lfx/kotlin/control/Expr$Neg;-><init>(Lfx/kotlin/control/Expr;)V

    return-object p0
.end method

.method public equals(Ljava/lang/Object;)Z
    .registers 5

    const/4 v0, 0x1

    if-ne p0, p1, :cond_0

    return v0

    :cond_0
    instance-of v1, p1, Lfx/kotlin/control/Expr$Neg;

    const/4 v2, 0x0

    if-nez v1, :cond_1

    return v2

    :cond_1
    check-cast p1, Lfx/kotlin/control/Expr$Neg;

    iget-object p0, p0, Lfx/kotlin/control/Expr$Neg;->e:Lfx/kotlin/control/Expr;

    iget-object p1, p1, Lfx/kotlin/control/Expr$Neg;->e:Lfx/kotlin/control/Expr;

    invoke-static {p0, p1}, Lkotlin/jvm/internal/Intrinsics;->areEqual(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result p0

    if-nez p0, :cond_2

    return v2

    :cond_2
    return v0
.end method

.method public final getE()Lfx/kotlin/control/Expr;
    .registers 1

    .line 8
    iget-object p0, p0, Lfx/kotlin/control/Expr$Neg;->e:Lfx/kotlin/control/Expr;

    return-object p0
.end method

.method public hashCode()I
    .registers 1

    iget-object p0, p0, Lfx/kotlin/control/Expr$Neg;->e:Lfx/kotlin/control/Expr;

    invoke-virtual {p0}, Ljava/lang/Object;->hashCode()I

    move-result p0

    return p0
.end method

.method public toString()Ljava/lang/String;
    .registers 3

    iget-object p0, p0, Lfx/kotlin/control/Expr$Neg;->e:Lfx/kotlin/control/Expr;

    new-instance v0, Ljava/lang/StringBuilder;

    const-string v1, "Neg(e="

    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    const-string p0, ")"

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method
