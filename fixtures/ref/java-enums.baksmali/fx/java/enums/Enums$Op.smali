.class public abstract enum Lfx/java/enums/Enums$Op;
.super Ljava/lang/Enum;
.source "Enums.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/enums/Enums;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x4409
    name = "Op"
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Enum<",
        "Lfx/java/enums/Enums$Op;",
        ">;"
    }
.end annotation


# static fields
.field private static final synthetic $VALUES:[Lfx/java/enums/Enums$Op;

.field public static final enum MINUS:Lfx/java/enums/Enums$Op;

.field public static final enum PLUS:Lfx/java/enums/Enums$Op;

.field public static final enum TIMES:Lfx/java/enums/Enums$Op;


# instance fields
.field private final symbol:Ljava/lang/String;


# direct methods
.method private static synthetic $values()[Lfx/java/enums/Enums$Op;
    .registers 3

    .line 38
    sget-object v0, Lfx/java/enums/Enums$Op;->PLUS:Lfx/java/enums/Enums$Op;

    sget-object v1, Lfx/java/enums/Enums$Op;->TIMES:Lfx/java/enums/Enums$Op;

    sget-object v2, Lfx/java/enums/Enums$Op;->MINUS:Lfx/java/enums/Enums$Op;

    filled-new-array {v0, v1, v2}, [Lfx/java/enums/Enums$Op;

    move-result-object v0

    return-object v0
.end method

.method static constructor <clinit>()V
    .registers 5

    .line 39
    new-instance v0, Lfx/java/enums/Enums$Op$1;

    const-string v1, "PLUS"

    const/4 v2, 0x0

    const-string v3, "+"

    const/4 v4, 0x0

    invoke-direct {v0, v1, v2, v3, v4}, Lfx/java/enums/Enums$Op$1;-><init>(Ljava/lang/String;ILjava/lang/String;Lfx/java/enums/Enums-IA;)V

    sput-object v0, Lfx/java/enums/Enums$Op;->PLUS:Lfx/java/enums/Enums$Op;

    .line 45
    new-instance v0, Lfx/java/enums/Enums$Op$2;

    const/4 v1, 0x1

    const-string v2, "*"

    const-string v3, "TIMES"

    invoke-direct {v0, v3, v1, v2, v4}, Lfx/java/enums/Enums$Op$2;-><init>(Ljava/lang/String;ILjava/lang/String;Lfx/java/enums/Enums-IA;)V

    sput-object v0, Lfx/java/enums/Enums$Op;->TIMES:Lfx/java/enums/Enums$Op;

    .line 51
    new-instance v0, Lfx/java/enums/Enums$Op$3;

    const/4 v1, 0x2

    const-string v2, "-"

    const-string v3, "MINUS"

    invoke-direct {v0, v3, v1, v2, v4}, Lfx/java/enums/Enums$Op$3;-><init>(Ljava/lang/String;ILjava/lang/String;Lfx/java/enums/Enums-IA;)V

    sput-object v0, Lfx/java/enums/Enums$Op;->MINUS:Lfx/java/enums/Enums$Op;

    .line 38
    invoke-static {}, Lfx/java/enums/Enums$Op;->$values()[Lfx/java/enums/Enums$Op;

    move-result-object v0

    sput-object v0, Lfx/java/enums/Enums$Op;->$VALUES:[Lfx/java/enums/Enums$Op;

    return-void
.end method

.method private constructor <init>(Ljava/lang/String;ILjava/lang/String;)V
    .registers 4
    .param p3, "symbol"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x1000,
            0x1000,
            0x0
        }
        names = {
            "$enum$name",
            "$enum$ordinal",
            "symbol"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/lang/String;",
            ")V"
        }
    .end annotation

    .line 65
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V

    .line 66
    iput-object p3, p0, Lfx/java/enums/Enums$Op;->symbol:Ljava/lang/String;

    .line 67
    return-void
.end method

.method synthetic constructor <init>(Ljava/lang/String;ILjava/lang/String;Lfx/java/enums/Enums-IA;)V
    .registers 5

    invoke-direct {p0, p1, p2, p3}, Lfx/java/enums/Enums$Op;-><init>(Ljava/lang/String;ILjava/lang/String;)V

    return-void
.end method

.method public static valueOf(Ljava/lang/String;)Lfx/java/enums/Enums$Op;
    .registers 2
    .param p0, "name"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x8000
        }
        names = {
            "name"
        }
    .end annotation

    .line 38
    const-class v0, Lfx/java/enums/Enums$Op;

    invoke-static {v0, p0}, Ljava/lang/Enum;->valueOf(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;

    move-result-object v0

    check-cast v0, Lfx/java/enums/Enums$Op;

    return-object v0
.end method

.method public static values()[Lfx/java/enums/Enums$Op;
    .registers 1

    .line 38
    sget-object v0, Lfx/java/enums/Enums$Op;->$VALUES:[Lfx/java/enums/Enums$Op;

    invoke-virtual {v0}, [Lfx/java/enums/Enums$Op;->clone()Ljava/lang/Object;

    move-result-object v0

    check-cast v0, [Lfx/java/enums/Enums$Op;

    return-object v0
.end method


# virtual methods
.method public abstract apply(II)I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "b"
        }
    .end annotation
.end method

.method public symbol()Ljava/lang/String;
    .registers 2

    .line 72
    iget-object v0, p0, Lfx/java/enums/Enums$Op;->symbol:Ljava/lang/String;

    return-object v0
.end method
