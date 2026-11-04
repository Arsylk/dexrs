.class public final Lfx/kotlin/control/Expr$Add;
.super Lfx/kotlin/control/Expr;
.source "SourceFile"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/kotlin/control/Expr;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Add"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\"\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0002\u0008\u000b\n\u0002\u0010\u000b\n\u0000\n\u0002\u0010\u0000\n\u0000\n\u0002\u0010\u0008\n\u0000\n\u0002\u0010\u000e\u0008\u0086\u0008\u0018\u00002\u00020\u0001B\u0017\u0012\u0006\u0010\u0002\u001a\u00020\u0001\u0012\u0006\u0010\u0003\u001a\u00020\u0001\u00a2\u0006\u0004\u0008\u0004\u0010\u0005J\t\u0010\t\u001a\u00020\u0001H\u00c6\u0003J\t\u0010\n\u001a\u00020\u0001H\u00c6\u0003J\u001d\u0010\u000b\u001a\u00020\u00002\u0008\u0008\u0002\u0010\u0002\u001a\u00020\u00012\u0008\u0008\u0002\u0010\u0003\u001a\u00020\u0001H\u00c6\u0001J\u0014\u0010\u000c\u001a\u00020\r2\u0008\u0010\u000e\u001a\u0004\u0018\u00010\u000fH\u00d6\u0083\u0004J\n\u0010\u0010\u001a\u00020\u0011H\u00d6\u0081\u0004J\n\u0010\u0012\u001a\u00020\u0013H\u00d6\u0081\u0004R\u0011\u0010\u0002\u001a\u00020\u0001\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0006\u0010\u0007R\u0011\u0010\u0003\u001a\u00020\u0001\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0008\u0010\u0007"
    }
    d2 = {
        "Lfx/kotlin/control/Expr$Add;",
        "Lfx/kotlin/control/Expr;",
        "l",
        "r",
        "<init>",
        "(Lfx/kotlin/control/Expr;Lfx/kotlin/control/Expr;)V",
        "getL",
        "()Lfx/kotlin/control/Expr;",
        "getR",
        "component1",
        "component2",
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
.field private final l:Lfx/kotlin/control/Expr;

.field private final r:Lfx/kotlin/control/Expr;


# direct methods
.method public constructor <init>(Lfx/kotlin/control/Expr;Lfx/kotlin/control/Expr;)V
    .registers 4

    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    invoke-virtual {p2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    const/4 v0, 0x0

    .line 7
    invoke-direct {p0, v0}, Lfx/kotlin/control/Expr;-><init>(Lkotlin/jvm/internal/DefaultConstructorMarker;)V

    iput-object p1, p0, Lfx/kotlin/control/Expr$Add;->l:Lfx/kotlin/control/Expr;

    iput-object p2, p0, Lfx/kotlin/control/Expr$Add;->r:Lfx/kotlin/control/Expr;

    return-void
.end method

.method public static synthetic copy$default(Lfx/kotlin/control/Expr$Add;Lfx/kotlin/control/Expr;Lfx/kotlin/control/Expr;ILjava/lang/Object;)Lfx/kotlin/control/Expr$Add;
    .registers 5

    and-int/lit8 p4, p3, 0x1

    if-eqz p4, :cond_0

    iget-object p1, p0, Lfx/kotlin/control/Expr$Add;->l:Lfx/kotlin/control/Expr;

    :cond_0
    and-int/lit8 p3, p3, 0x2

    if-eqz p3, :cond_1

    iget-object p2, p0, Lfx/kotlin/control/Expr$Add;->r:Lfx/kotlin/control/Expr;

    :cond_1
    invoke-virtual {p0, p1, p2}, Lfx/kotlin/control/Expr$Add;->copy(Lfx/kotlin/control/Expr;Lfx/kotlin/control/Expr;)Lfx/kotlin/control/Expr$Add;

    move-result-object p0

    return-object p0
.end method


# virtual methods
.method public final component1()Lfx/kotlin/control/Expr;
    .registers 1

    iget-object p0, p0, Lfx/kotlin/control/Expr$Add;->l:Lfx/kotlin/control/Expr;

    return-object p0
.end method

.method public final component2()Lfx/kotlin/control/Expr;
    .registers 1

    iget-object p0, p0, Lfx/kotlin/control/Expr$Add;->r:Lfx/kotlin/control/Expr;

    return-object p0
.end method

.method public final copy(Lfx/kotlin/control/Expr;Lfx/kotlin/control/Expr;)Lfx/kotlin/control/Expr$Add;
    .registers 3

    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    invoke-virtual {p2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    new-instance p0, Lfx/kotlin/control/Expr$Add;

    invoke-direct {p0, p1, p2}, Lfx/kotlin/control/Expr$Add;-><init>(Lfx/kotlin/control/Expr;Lfx/kotlin/control/Expr;)V

    return-object p0
.end method

.method public equals(Ljava/lang/Object;)Z
    .registers 6

    const/4 v0, 0x1

    if-ne p0, p1, :cond_0

    return v0

    :cond_0
    instance-of v1, p1, Lfx/kotlin/control/Expr$Add;

    const/4 v2, 0x0

    if-nez v1, :cond_1

    return v2

    :cond_1
    check-cast p1, Lfx/kotlin/control/Expr$Add;

    iget-object v1, p0, Lfx/kotlin/control/Expr$Add;->l:Lfx/kotlin/control/Expr;

    iget-object v3, p1, Lfx/kotlin/control/Expr$Add;->l:Lfx/kotlin/control/Expr;

    invoke-static {v1, v3}, Lkotlin/jvm/internal/Intrinsics;->areEqual(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result v1

    if-nez v1, :cond_2

    return v2

    :cond_2
    iget-object p0, p0, Lfx/kotlin/control/Expr$Add;->r:Lfx/kotlin/control/Expr;

    iget-object p1, p1, Lfx/kotlin/control/Expr$Add;->r:Lfx/kotlin/control/Expr;

    invoke-static {p0, p1}, Lkotlin/jvm/internal/Intrinsics;->areEqual(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result p0

    if-nez p0, :cond_3

    return v2

    :cond_3
    return v0
.end method

.method public final getL()Lfx/kotlin/control/Expr;
    .registers 1

    .line 7
    iget-object p0, p0, Lfx/kotlin/control/Expr$Add;->l:Lfx/kotlin/control/Expr;

    return-object p0
.end method

.method public final getR()Lfx/kotlin/control/Expr;
    .registers 1

    .line 7
    iget-object p0, p0, Lfx/kotlin/control/Expr$Add;->r:Lfx/kotlin/control/Expr;

    return-object p0
.end method

.method public hashCode()I
    .registers 2

    iget-object v0, p0, Lfx/kotlin/control/Expr$Add;->l:Lfx/kotlin/control/Expr;

    invoke-virtual {v0}, Ljava/lang/Object;->hashCode()I

    move-result v0

    mul-int/lit8 v0, v0, 0x1f

    iget-object p0, p0, Lfx/kotlin/control/Expr$Add;->r:Lfx/kotlin/control/Expr;

    invoke-virtual {p0}, Ljava/lang/Object;->hashCode()I

    move-result p0

    add-int/2addr p0, v0

    return p0
.end method

.method public toString()Ljava/lang/String;
    .registers 4

    iget-object v0, p0, Lfx/kotlin/control/Expr$Add;->l:Lfx/kotlin/control/Expr;

    iget-object p0, p0, Lfx/kotlin/control/Expr$Add;->r:Lfx/kotlin/control/Expr;

    new-instance v1, Ljava/lang/StringBuilder;

    const-string v2, "Add(l="

    invoke-direct {v1, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    const-string v0, ", r="

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    const-string p0, ")"

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method
