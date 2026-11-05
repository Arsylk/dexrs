.class public final Lfx/java/java17/Expr$Const;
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
    name = "Const"
.end annotation


# instance fields
.field private final value:I


# direct methods
.method private synthetic $record$equals(Ljava/lang/Object;)Z
    .registers 3

    instance-of v0, p1, Lfx/java/java17/Expr$Const;

    if-eqz v0, :cond_0

    check-cast p1, Lfx/java/java17/Expr$Const;

    iget v0, p0, Lfx/java/java17/Expr$Const;->value:I

    iget p1, p1, Lfx/java/java17/Expr$Const;->value:I

    if-ne v0, p1, :cond_0

    const/4 p1, 0x1

    return p1

    :cond_0
    const/4 p1, 0x0

    return p1
.end method

.method private synthetic $record$getFieldsAsObjects()[Ljava/lang/Object;
    .registers 2

    iget v0, p0, Lfx/java/java17/Expr$Const;->value:I

    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v0

    filled-new-array {v0}, [Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method public constructor <init>(I)V
    .registers 2
    .param p1, "value"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "value"
        }
    .end annotation

    .line 9
    invoke-direct {p0}, Lcom/android/tools/r8/RecordTag;-><init>()V

    iput p1, p0, Lfx/java/java17/Expr$Const;->value:I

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

    .line 9
    invoke-direct {p0, p1}, Lfx/java/java17/Expr$Const;->$record$equals(Ljava/lang/Object;)Z

    move-result v0

    return v0
.end method

.method public final hashCode()I
    .registers 2

    .line 9
    iget v0, p0, Lfx/java/java17/Expr$Const;->value:I

    invoke-static {v0}, Lfx/java/java17/Expr$Const$0;->m(I)I

    move-result v0

    return v0
.end method

.method public final toString()Ljava/lang/String;
    .registers 4

    .line 9
    invoke-direct {p0}, Lfx/java/java17/Expr$Const;->$record$getFieldsAsObjects()[Ljava/lang/Object;

    move-result-object v0

    const-class v1, Lfx/java/java17/Expr$Const;

    const-string v2, "value"

    invoke-static {v0, v1, v2}, Lfx/java/java17/Expr$Add$0;->m([Ljava/lang/Object;Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public value()I
    .registers 2

    .line 9
    iget v0, p0, Lfx/java/java17/Expr$Const;->value:I

    return v0
.end method
