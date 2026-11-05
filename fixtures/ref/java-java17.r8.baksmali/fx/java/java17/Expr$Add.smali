.class public final Lfx/java/java17/Expr$Add;
.super Lcom/android/tools/r8/RecordTag;
.source "SourceFile"

# interfaces
.implements Lfx/java/java17/Expr;


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/java17/Expr;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Add"
.end annotation


# instance fields
.field private final left:Lfx/java/java17/Expr;

.field private final right:Lfx/java/java17/Expr;


# direct methods
.method public constructor <init>(Lfx/java/java17/Expr;Lfx/java/java17/Expr;)V
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "left",
            "right"
        }
    .end annotation

    .line 15
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-object p1, p0, Lfx/java/java17/Expr$Add;->left:Lfx/java/java17/Expr;

    iput-object p2, p0, Lfx/java/java17/Expr$Add;->right:Lfx/java/java17/Expr;

    return-void
.end method


# virtual methods
.method public final equals(Ljava/lang/Object;)Z
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    .line 15
    instance-of v0, p1, Lfx/java/java17/Expr$Add;

    if-eqz v0, :cond_0

    check-cast p1, Lfx/java/java17/Expr$Add;

    iget-object v0, p0, Lfx/java/java17/Expr$Add;->left:Lfx/java/java17/Expr;

    iget-object v1, p1, Lfx/java/java17/Expr$Add;->left:Lfx/java/java17/Expr;

    invoke-static {v0, v1}, Ljava/util/Objects;->equals(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_0

    iget-object p0, p0, Lfx/java/java17/Expr$Add;->right:Lfx/java/java17/Expr;

    iget-object p1, p1, Lfx/java/java17/Expr$Add;->right:Lfx/java/java17/Expr;

    invoke-static {p0, p1}, Ljava/util/Objects;->equals(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result p0

    if-eqz p0, :cond_0

    const/4 p0, 0x1

    return p0

    :cond_0
    const/4 p0, 0x0

    return p0
.end method

.method public final hashCode()I
    .registers 2

    .line 15
    iget-object v0, p0, Lfx/java/java17/Expr$Add;->left:Lfx/java/java17/Expr;

    iget-object p0, p0, Lfx/java/java17/Expr$Add;->right:Lfx/java/java17/Expr;

    invoke-static {v0}, Ljava/util/Objects;->hashCode(Ljava/lang/Object;)I

    move-result v0

    mul-int/lit8 v0, v0, 0x1f

    invoke-static {p0}, Ljava/util/Objects;->hashCode(Ljava/lang/Object;)I

    move-result p0

    add-int/2addr p0, v0

    return p0
.end method

.method public left()Lfx/java/java17/Expr;
    .registers 1

    .line 15
    iget-object p0, p0, Lfx/java/java17/Expr$Add;->left:Lfx/java/java17/Expr;

    return-object p0
.end method

.method public right()Lfx/java/java17/Expr;
    .registers 1

    .line 15
    iget-object p0, p0, Lfx/java/java17/Expr$Add;->right:Lfx/java/java17/Expr;

    return-object p0
.end method

.method public final toString()Ljava/lang/String;
    .registers 6

    .line 15
    iget-object v0, p0, Lfx/java/java17/Expr$Add;->left:Lfx/java/java17/Expr;

    iget-object p0, p0, Lfx/java/java17/Expr$Add;->right:Lfx/java/java17/Expr;

    const/4 v1, 0x2

    new-array v1, v1, [Ljava/lang/Object;

    const/4 v2, 0x0

    aput-object v0, v1, v2

    const/4 v0, 0x1

    aput-object p0, v1, v0

    const-string p0, "left;right"

    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result v3

    if-nez v3, :cond_0

    new-array p0, v2, [Ljava/lang/String;

    goto :goto_0

    :cond_0
    const-string v3, ";"

    invoke-virtual {p0, v3}, Ljava/lang/String;->split(Ljava/lang/String;)[Ljava/lang/String;

    move-result-object p0

    :goto_0
    new-instance v3, Ljava/lang/StringBuilder;

    const-class v4, Lfx/java/java17/Expr$Add;

    invoke-virtual {v4}, Ljava/lang/Class;->getSimpleName()Ljava/lang/String;

    move-result-object v4

    invoke-direct {v3, v4}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    const-string v4, "["

    invoke-virtual {v3, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    :goto_1
    array-length v4, p0

    if-ge v2, v4, :cond_2

    aget-object v4, p0, v2

    invoke-virtual {v3, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string v4, "="

    invoke-virtual {v3, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    aget-object v4, v1, v2

    invoke-virtual {v3, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    array-length v4, p0

    sub-int/2addr v4, v0

    if-eq v2, v4, :cond_1

    const-string v4, ", "

    invoke-virtual {v3, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    :cond_1
    add-int/lit8 v2, v2, 0x1

    goto :goto_1

    :cond_2
    const-string p0, "]"

    invoke-virtual {v3, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v3}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method
