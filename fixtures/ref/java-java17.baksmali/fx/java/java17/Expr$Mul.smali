.class public final Lfx/java/java17/Expr$Mul;
.super Lcom/android/tools/r8/RecordTag;
.source "Expr.java"

# interfaces
.implements Lfx/java/java17/Expr;


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/java17/Expr;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Mul"
.end annotation


# instance fields
.field private final left:Lfx/java/java17/Expr;

.field private final right:Lfx/java/java17/Expr;


# direct methods
.method private synthetic $record$equals(Ljava/lang/Object;)Z
    .registers 4

    instance-of v0, p1, Lfx/java/java17/Expr$Mul;

    if-eqz v0, :cond_0

    check-cast p1, Lfx/java/java17/Expr$Mul;

    iget-object v0, p0, Lfx/java/java17/Expr$Mul;->left:Lfx/java/java17/Expr;

    iget-object v1, p1, Lfx/java/java17/Expr$Mul;->left:Lfx/java/java17/Expr;

    invoke-static {v0, v1}, Ljava/util/Objects;->equals(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_0

    iget-object v0, p0, Lfx/java/java17/Expr$Mul;->right:Lfx/java/java17/Expr;

    iget-object p1, p1, Lfx/java/java17/Expr$Mul;->right:Lfx/java/java17/Expr;

    invoke-static {v0, p1}, Ljava/util/Objects;->equals(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result p1

    if-eqz p1, :cond_0

    const/4 p1, 0x1

    return p1

    :cond_0
    const/4 p1, 0x0

    return p1
.end method

.method private synthetic $record$getFieldsAsObjects()[Ljava/lang/Object;
    .registers 3

    iget-object v0, p0, Lfx/java/java17/Expr$Mul;->left:Lfx/java/java17/Expr;

    iget-object v1, p0, Lfx/java/java17/Expr$Mul;->right:Lfx/java/java17/Expr;

    filled-new-array {v0, v1}, [Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method public constructor <init>(Lfx/java/java17/Expr;Lfx/java/java17/Expr;)V
    .registers 3
    .param p1, "left"    # Lfx/java/java17/Expr;
    .param p2, "right"    # Lfx/java/java17/Expr;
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

    .line 18
    invoke-direct {p0}, Lcom/android/tools/r8/RecordTag;-><init>()V

    iput-object p1, p0, Lfx/java/java17/Expr$Mul;->left:Lfx/java/java17/Expr;

    iput-object p2, p0, Lfx/java/java17/Expr$Mul;->right:Lfx/java/java17/Expr;

    return-void
.end method


# virtual methods
.method public final equals(Ljava/lang/Object;)Z
    .registers 3
    .param p1, "o"    # Ljava/lang/Object;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    .line 18
    invoke-direct {p0, p1}, Lfx/java/java17/Expr$Mul;->$record$equals(Ljava/lang/Object;)Z

    move-result v0

    return v0
.end method

.method public final hashCode()I
    .registers 3

    .line 18
    iget-object v0, p0, Lfx/java/java17/Expr$Mul;->left:Lfx/java/java17/Expr;

    iget-object v1, p0, Lfx/java/java17/Expr$Mul;->right:Lfx/java/java17/Expr;

    invoke-static {v0, v1}, Lfx/java/java17/Expr$Add$1;->m(Ljava/lang/Object;Ljava/lang/Object;)I

    move-result v0

    return v0
.end method

.method public left()Lfx/java/java17/Expr;
    .registers 2

    .line 18
    iget-object v0, p0, Lfx/java/java17/Expr$Mul;->left:Lfx/java/java17/Expr;

    return-object v0
.end method

.method public right()Lfx/java/java17/Expr;
    .registers 2

    .line 18
    iget-object v0, p0, Lfx/java/java17/Expr$Mul;->right:Lfx/java/java17/Expr;

    return-object v0
.end method

.method public final toString()Ljava/lang/String;
    .registers 4

    .line 18
    invoke-direct {p0}, Lfx/java/java17/Expr$Mul;->$record$getFieldsAsObjects()[Ljava/lang/Object;

    move-result-object v0

    const-class v1, Lfx/java/java17/Expr$Mul;

    const-string v2, "left;right"

    invoke-static {v0, v1, v2}, Lfx/java/java17/Expr$Add$0;->m([Ljava/lang/Object;Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
