.class final Lri/Shapes$Box;
.super Ljava/lang/Object;
.source "SourceFile"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lri/Shapes;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x18
    name = "Box"
.end annotation


# instance fields
.field final f:[I


# direct methods
.method public constructor <init>([I)V
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "f"
        }
    .end annotation

    .line 159
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 160
    iput-object p1, p0, Lri/Shapes$Box;->f:[I

    return-void
.end method


# virtual methods
.method public fill()V
    .registers 4

    .line 164
    iget-object v0, p0, Lri/Shapes$Box;->f:[I

    const/4 v1, 0x0

    const/4 v2, 0x5

    aput v2, v0, v1

    return-void
.end method
