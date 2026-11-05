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

    iget p0, p0, Lfx/java/java17/Expr$Const;->value:I

    iget p1, p1, Lfx/java/java17/Expr$Const;->value:I

    if-ne p0, p1, :cond_0

    const/4 p0, 0x1

    return p0

    :cond_0
    const/4 p0, 0x0

    return p0
.end method

.method private synthetic $record$getFieldsAsObjects()[Ljava/lang/Object;
    .registers 1

    iget p0, p0, Lfx/java/java17/Expr$Const;->value:I

    invoke-static {p0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p0

    filled-new-array {p0}, [Ljava/lang/Object;

    move-result-object p0

    return-object p0
.end method

.method public constructor <init>(I)V
    .registers 2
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
    .registers 2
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

    move-result p0

    return p0
.end method

.method public final hashCode()I
    .registers 1

    .line 9
    iget p0, p0, Lfx/java/java17/Expr$Const;->value:I

    invoke-static {p0}, Lfx/java/java17/Expr$Add$0;->m(I)I

    move-result p0

    return p0
.end method

.method public final toString()Ljava/lang/String;
    .registers 3

    .line 9
    invoke-direct {p0}, Lfx/java/java17/Expr$Const;->$record$getFieldsAsObjects()[Ljava/lang/Object;

    move-result-object p0

    const-class v0, Lfx/java/java17/Expr$Const;

    const-string v1, "value"

    invoke-static {p0, v0, v1}, Lfx/java/java17/Expr$Add$0;->m([Ljava/lang/Object;Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public value()I
    .registers 1

    .line 9
    iget p0, p0, Lfx/java/java17/Expr$Const;->value:I

    return p0
.end method
