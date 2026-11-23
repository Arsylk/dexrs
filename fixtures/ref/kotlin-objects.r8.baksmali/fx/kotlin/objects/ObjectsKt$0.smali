.class public final synthetic Lfx/kotlin/objects/ObjectsKt$0;
.super Ljava/lang/Object;
.source "SourceFile"

# interfaces
.implements Lkotlin/jvm/functions/Function1;


# instance fields
.field public final synthetic $r8$classId:B


# direct methods
.method public synthetic constructor <init>(B)V
    .registers 2

    iput-byte p1, p0, Lfx/kotlin/objects/ObjectsKt$0;->$r8$classId:B

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public final invoke(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 2

    iget-byte p0, p0, Lfx/kotlin/objects/ObjectsKt$0;->$r8$classId:B

    check-cast p1, Lfx/kotlin/objects/Screen;

    packed-switch p0, :pswitch_data_0

    invoke-static {p1}, Lfx/kotlin/objects/ObjectsKt;->$r8$lambda$Fq8SyXfEMI1icJOcJ9dJepWTs34(Lfx/kotlin/objects/Screen;)Ljava/lang/CharSequence;

    move-result-object p0

    return-object p0

    :pswitch_0
    invoke-static {p1}, Lfx/kotlin/objects/ObjectsKt;->$r8$lambda$75hRXE-ZvGprnl-1V43-GLfpKWQ(Lfx/kotlin/objects/Screen;)Ljava/lang/CharSequence;

    move-result-object p0

    return-object p0

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method
