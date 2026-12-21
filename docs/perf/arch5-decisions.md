# Arch5 lifetime inventory

The ranges group the conditions, selections, state mutations and cleanup calls in the three host drivers. Line numbers refer to arch5. The site index includes nested predicates, optional fallbacks and host operations, even when Rust already decides the branch. It excludes type declarations. A host action can still contain portable sequencing. The last column identifies remaining ownership work.

| File | Handwritten code before | After | Removed |
|---|---:|---:|---:|
| run-engine-session | 881 | 874 | 7 |
| run-engine-effects | 840 | 834 | 6 |
| run-managed-team | 801 | 798 | 3 |

## run-engine-session

| Lines | Decision family | Host constraints | Remaining portable work |
|---|---|---|---|
| 1–230 | System, compaction and worker projections | Read callback identity and session references | Tool selection, metadata defaults and inheritance projection |
| 231–345 | Capture, lease and restore | Capture accessors, preserve owner identity, construct runtime | Snapshot restoration order and derived fields |
| 346–383 | Team surface | Bind live options and look up attached team | Surface attachment and callback binding order |
| 384–519 | Compaction, run and stream admission | Invoke supplied functions, preserve sync throws and stream identity | Initialization, observer installation and cancellation sequence |
| 520–688 | Drive preparation, memory, storage, history and tools | Callback references, signal and timer handles, model and tool registration | Conditional registration, drive packet assembly and checkpoint ownership |
| 689–746 | Terminal publication and lifecycle | Await callbacks and preserve original error objects | Cleanup sequence, active handle removal and report attachment |
| 747–828 | History, snapshot, idle input and memory | Object identity and lazy materialization | Checkpoint selection and detached history restoration |
| 829–935 | Reset, cancel, idle and close | Abort and promise identity, release callbacks | Seal order, checkpoint retention and registration retirement |

Branch and state sites at lines 136, 137, 140, 141, 151, 161, 163, 166, 172, 173, 177, 182, 189, 191, 192, 196, 208, 209, 213, 216, 227, 233, 245, 246, 248, 249, 251, 253, 255, 256, 260, 261, 263, 264, 266, 267, 268, 269, 270, 272, 273, 274, 275, 295, 297, 301, 303, 308, 314, 317, 323, 325, 326, 327, 328, 331, 332, 333, 334, 336, 340, 342, 355, 356, 359, 364, 365, 375, 377, 387, 388, 397, 399, 400, 402, 406, 407, 409, 412, 415, 416, 418, 426, 427, 436, 437, 439, 442, 443, 446, 459, 468, 470, 472, 475, 476, 480, 483, 487, 491, 493, 495, 496, 498, 506, 509, 510, 512, 539, 541, 542, 549, 550, 552, 554, 555, 556, 557, 560, 561, 566, 568, 569, 571, 577, 578, 580, 584, 589, 593, 594, 599, 602, 607, 609, 610, 611, 612, 616, 617, 619, 623, 630, 631, 632, 633, 634, 635, 636, 637, 638, 639, 640, 641, 642, 643, 644, 645, 651, 652, 656, 658, 659, 660, 663, 665, 666, 667, 668, 670, 674, 677, 680, 681, 684, 698, 699, 700, 701, 702, 712, 715, 717, 718, 720, 723, 725, 726, 729, 731, 732, 733, 735, 736, 738, 739, 740, 742, 748, 750, 752, 754, 756, 757, 759, 765, 766, 769, 774, 775, 776, 782, 787, 788, 791, 796, 798, 799, 800, 806, 807, 808, 818, 819, 820, 824, 825, 831, 833, 834, 836, 837, 838, 843, 844, 845, 851, 852, 853, 858, 859, 860, 861, 862, 863, 872, 881, 883, 887, 889, 891, 892, 894, 896, 897, 900, 905, 906, 907, 910, 916, 917, 922, 923, 924, 925, 928, 929, 931, 932.

## run-engine-effects

| Lines | Decision family | Host constraints | Remaining portable work |
|---|---|---|---|
| 1–143 | Logger, timer, signal and observation setup | Read logger and observer references, retain timers | Correlation defaults and registration order |
| 144–204 | Tool slots and policy port | Live parsed values and callback identities | Linked capability list, slot reuse and policy initialization |
| 205–252 | Failure, launch, timer and around closure | Promise reactions and user callbacks | Pending set ownership and cancellation order |
| 253–337 | Interception and detached callbacks | Await interceptor and retain exceptions | Detached response routing and state cleanup |
| 338–410 | Batch settlement and review | Await tasks and dispatch callbacks | Publication sequence, receipt materialization and pending removal |
| 411–549 | Host effect dispatch, model and hooks | Execute typed effect, user callbacks and iterator pulls | Error classification, fallback selection and call arguments |
| 550–593 | Tool preparation, approval and review | Call policy callbacks and read arguments | Capability retention and timed callback ordering |
| 594–658 | Tool start and nested program | Connect context, broker, clock and checkpoint | Program setup, notification options and deadline selection |
| 659–719 | Lifecycle, memory and catalog | Callback references and live registry snapshot | Catalog routing and snapshot assembly |
| 720–852 | Around continuation, result, fault and shutdown | Live signal, promises and original errors | Cancellation, retirement and cleanup ordering |

Branch and state sites at lines 72, 77, 79, 82, 85, 86, 90, 96, 112, 120, 121, 122, 132, 134, 136, 137, 145, 147, 152, 154, 156, 157, 162, 167, 168, 169, 173, 174, 175, 178, 182, 186, 187, 189, 195, 198, 201, 210, 211, 218, 219, 221, 222, 228, 229, 231, 234, 235, 236, 242, 243, 244, 245, 246, 247, 248, 249, 250, 254, 257, 258, 259, 260, 261, 262, 265, 267, 275, 278, 288, 289, 292, 293, 296, 298, 299, 302, 304, 313, 316, 317, 318, 321, 327, 330, 335, 336, 343, 344, 345, 346, 348, 351, 353, 355, 356, 357, 358, 364, 366, 367, 368, 369, 372, 377, 387, 389, 394, 395, 396, 398, 403, 406, 407, 408, 412, 413, 414, 416, 417, 425, 429, 432, 434, 436, 440, 443, 446, 448, 449, 452, 454, 456, 459, 460, 462, 465, 471, 472, 473, 475, 478, 480, 481, 486, 488, 493, 495, 498, 501, 503, 504, 505, 506, 509, 513, 517, 520, 521, 523, 525, 527, 530, 535, 536, 537, 538, 540, 541, 543, 546, 548, 549, 550, 554, 558, 559, 562, 567, 569, 570, 574, 579, 581, 584, 586, 589, 592, 593, 594, 597, 598, 602, 603, 604, 606, 609, 610, 611, 615, 618, 621, 623, 625, 630, 631, 637, 642, 644, 648, 649, 650, 654, 655, 659, 661, 663, 668, 670, 673, 676, 678, 680, 682, 683, 684, 685, 687, 688, 689, 690, 691, 692, 693, 694, 695, 700, 702, 705, 706, 707, 713, 715, 716, 718, 720, 721, 724, 725, 732, 737, 743, 744, 745, 746, 748, 754, 755, 764, 768, 770, 771, 773, 774, 775, 776, 784, 785, 786, 789, 792, 799, 801, 802, 803, 804, 805, 806, 807, 809, 810, 812, 813, 814, 816, 818, 819, 820, 823, 824, 826, 837, 843, 845, 846, 847.

## run-managed-team

| Lines | Decision family | Host constraints | Remaining portable work |
|---|---|---|---|
| 1–218 | Initialization, worker inheritance, configuration | Getter order, reference identity, signal and callback capture | Configuration assembly, setup and callback registration order |
| 219–285 | Lead, activation, wake and slot registration | Bind lead and worker handles and pending promises | Wake and capability publication sequence |
| 286–385 | Setup, worker run and wait control | Timers, member invocation and idle promise identity | Wait setup, fallback, completion and cancellation order |
| 386–437 | Observer subscription, member state and lookup | Subscribe and deliver to live listeners | Subscription lifetime and terminal snapshot selection |
| 438–487 | Delivery and local mail | Invoke user delivery and wait for completion | Delivery scheduling and failure propagation |
| 488–529 | Spawn | Worker factory, signal and promise identity | Failure handling and setup rollback |
| 530–590 | Member and team termination | Close callbacks, timers and retained promises | Close sequence, member removal and terminal publication |
| 591–639 | Lead run, snapshot, idle and send | Call lead and forward signals | Snapshot fallback and event dispatch order |
| 640–729 | Progress, links and worker control | Subscribe callbacks, connect workers and lead | Pending wait cancellation and observer fan-out |
| 730–835 | Public surface and shutdown | Return live handles and promises, sync throw timing | Progress defaults, worker removal and disposal order |

Branch and state sites at lines 51, 53, 60, 61, 62, 63, 66, 68, 69, 70, 71, 74, 80, 85, 86, 87, 96, 97, 100, 102, 103, 105, 106, 107, 108, 109, 119, 125, 128, 129, 136, 138, 139, 140, 144, 145, 147, 154, 155, 157, 158, 159, 160, 161, 175, 178, 182, 183, 189, 194, 204, 209, 210, 211, 213, 214, 215, 222, 223, 224, 245, 248, 251, 255, 256, 257, 260, 263, 264, 269, 271, 274, 280, 282, 283, 290, 299, 303, 309, 310, 312, 315, 317, 318, 320, 323, 334, 335, 336, 337, 339, 341, 349, 351, 353, 354, 356, 357, 358, 359, 365, 371, 372, 376, 378, 382, 383, 387, 388, 389, 391, 409, 413, 420, 421, 423, 430, 432, 433, 441, 442, 445, 446, 448, 451, 457, 460, 462, 465, 471, 473, 474, 476, 477, 478, 479, 480, 481, 485, 489, 492, 497, 499, 500, 501, 503, 507, 508, 510, 511, 512, 515, 518, 519, 520, 521, 523, 524, 525, 533, 535, 536, 537, 538, 539, 544, 546, 547, 548, 549, 553, 559, 560, 571, 573, 574, 575, 576, 577, 578, 579, 580, 581, 583, 584, 586, 593, 594, 597, 600, 603, 604, 608, 614, 615, 616, 617, 620, 623, 628, 633, 634, 636, 640, 645, 648, 650, 655, 657, 658, 667, 670, 673, 676, 678, 681, 682, 683, 684, 687, 688, 693, 695, 698, 699, 700, 703, 705, 711, 714, 719, 723, 735, 738, 742, 743, 746, 747, 748, 749, 757, 758, 759, 764, 767, 768, 772, 782, 786, 788, 789, 792, 804, 805, 806, 816, 822, 823, 825, 826, 831, 832.
